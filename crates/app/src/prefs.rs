//! Launcher preferences (config.json "launcher"): renderer, start with Windows, what happens on game
//! launch / window close (tray), reduced motion. Plus the system-tray icon used when hiding.
use std::cell::RefCell;

use nether_core::paths::Paths;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use slint::ComponentHandle;

use crate::{AppWindow, Backend};
use slint::Model;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct LauncherPrefs {
    /// GPU rendering (off = software renderer; applies on restart)
    pub gpu: bool,
    pub autostart: bool,
    /// 0 keep open, 1 minimize, 2 hide to tray
    pub on_launch: i32,
    /// 0 quit, 1 hide to tray (default: the close button keeps Nether running in the tray)
    pub on_close: i32,
    /// stop ambient animations (saves GPU/CPU)
    pub calm: bool,
    /// accent colour (look::ACCENTS index, 0 = fire; 5 = the custom colour in accent_hex)
    pub accent: i32,
    /// custom accent "#RRGGBB" (accent 5)
    pub accent_hex: String,
    /// theme by name (look::all: built in or a themes/*.json file); empty = from the v8 index in `theme`
    pub theme_name: String,
    /// corners: 0 sharp, 1 default, 2 round (launcher and in game)
    pub corners: i32,
    /// v8 theme index (0 Nether Dark, 1 Nether Light; pre-v8 values 2/3 fold onto them); key "look" since v7 (old "theme" =
    /// OLED/Obsidian/Slate/Ice). Read only to fill `theme_name` once.
    #[serde(rename = "look")]
    pub theme: i32,
    /// reading-text size: 0 default, 1 large, 2 larger
    pub text: i32,
    /// Capes and cosmetics in game (the client mod looks up the players it sees at the cape service; off = no lookups)
    pub capes: bool,
    /// Discord Rich Presence (local Discord app only; off by default)
    pub discord: bool,
    /// download and install launcher updates by itself (installed copies only)
    pub auto_update: bool,
    /// memory (GB) new profiles start with; 0 = recommended for this PC (`rec_ram`)
    pub ram: i32,
    /// the first-run setup walkthrough was finished or skipped (it never shows again)
    pub setup_done: bool,
    /// interface sounds, launcher and in-game menus: 0 off, 1 quiet (default), 2 normal (app/sfx.rs, agent Sfx.java)
    pub sounds: i32,
    /// opt in to beta updates (GitHub prereleases); off = full releases only
    pub beta: bool,
    /// the Terms of Service and Privacy Policy version accepted (TERMS_VERSION; "" = never). Setup can write it too.
    pub terms: String,
}

/// The Terms of Service and Privacy Policy page (one page, privacy at #privacy).
pub const TERMS_URL: &str = "https://nether.clapbxt.com/terms/";
/// Their current version (the page's effective date). Raise it after an important change: everyone is asked to accept
/// again on their next start.
pub const TERMS_VERSION: &str = "2026-12-04";

impl Default for LauncherPrefs {
    fn default() -> Self { LauncherPrefs { gpu: true, autostart: false, on_launch: 1, on_close: 1, calm: false, accent: 0, accent_hex: String::new(), theme_name: String::new(), corners: 1, theme: 0, text: 0, capes: true, discord: true, auto_update: true, ram: 0, setup_done: false, sounds: 1, beta: false, terms: String::new() } }
}

/// Memory a new profile gets on a PC with `sys_gb` of RAM: enough for Nether profiles and light packs, never more
/// than about a third of the PC (Prism's advice: keep games under 50-70 % of RAM; 4-6 GB covers most modpacks).
pub fn rec_ram(sys_gb: i32) -> i32 {
    match sys_gb { ..=6 => 2, 7..=12 => 3, 13..=24 => 4, _ => 6 }
}

/// Memory (GB) for a new profile: the setup's pick, else the recommendation.
pub fn new_profile_ram(paths: &Paths, sys_gb: i32) -> i32 {
    let r = load(paths).ram;
    if r > 0 { r.clamp(1, 16) } else { rec_ram(sys_gb) }
}

pub fn load(paths: &Paths) -> LauncherPrefs {
    let v = nether_core::store::config(paths)["launcher"].clone();
    let mut p: LauncherPrefs = serde_json::from_value(v.clone()).unwrap_or_default();
    // pre-v7 themes: Ice (3) was the light one, every other one becomes NetherGlass Dark
    if v.get("look").is_none() && v["theme"].as_i64() == Some(3) { p.theme = 1; }
    // the close button used to default to Quit; settings saved before the tray became the default move over once
    // ("close2" is written on every save, so a later pick of "Quit the launcher" sticks)
    if v.is_object() && v.get("close2").is_none() { p.on_close = 1; }
    p.theme = (p.theme.max(0) % 2) as i32;
    if p.theme_name.trim().is_empty() { p.theme_name = if p.theme == 1 { "Nether Light" } else { "Nether Dark" }.into(); }
    p
}

pub fn save(paths: &Paths, p: &LauncherPrefs) -> anyhow::Result<()> {
    let was_on = load(paths).capes;
    let mut v: Value = serde_json::to_value(p)?;
    v["close2"] = Value::Bool(true);
    nether_core::store::update_config(paths, |o| { o.insert("launcher".into(), v); })?;
    // turning capes and cosmetics off deletes your entry at the cape service (now, or at the next sign-in)
    if was_on && !p.capes { crate::skin::forget_nether(paths, true); }
    Ok(())
}

/// Apply the GPU preference before creating the window. Both paths use Skia's platform font rasterizer; the setting
/// selects its OpenGL or software surface.
pub fn apply_renderer(paths: &Paths) {
    if std::env::var_os("SLINT_BACKEND").is_none() {
        std::env::set_var("SLINT_BACKEND", if load(paths).gpu { "winit-skia-opengl" } else { "winit-skia-software" });
    }
}

/// Command-line flag: start hidden in the tray (Windows startup uses it).
pub const TRAY_ARG: &str = "--tray";

/// Add or remove the launcher from Windows startup (HKCU Run key).
pub fn set_autostart(on: bool) -> std::io::Result<()> {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut cmd = std::process::Command::new("reg");
    if on {
        let exe = std::env::current_exe()?;
        // started with Windows: straight to the tray, no window (see TRAY_ARG)
        cmd.args(["add", KEY, "/v", "NetherClient", "/t", "REG_SZ", "/d", &format!("\"{}\" {TRAY_ARG}", exe.display()), "/f"]);
    } else {
        cmd.args(["delete", KEY, "/v", "NetherClient", "/f"]);
    }
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); } // no console window
    let out = cmd.output()?;
    if out.status.success() || !on { Ok(()) } else { Err(std::io::Error::other(String::from_utf8_lossy(&out.stderr).to_string())) }
}

// ---- system tray ----

thread_local! {
    static TRAY: RefCell<Option<tray_icon::TrayIcon>> = const { RefCell::new(None) };
    static TRAY_UI: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
}

/// Tray clicks arrive on the tray's thread; run them on the UI thread (no polling timer).
fn on_ui(f: impl FnOnce(&AppWindow) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || TRAY_UI.with(|w| if let Some(ui) = w.borrow().as_ref().and_then(|w| w.upgrade()) { f(&ui) }));
}

fn tray_icon_image(paths: &Paths) -> Option<tray_icon::Icon> {
    // the launcher's ghast icon at 32px
    let _ = paths;
    let img = image::load_from_memory(include_bytes!("../ui/assets/nether-icon.png")).ok()?.resize_exact(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
    tray_icon::Icon::from_rgba(img.into_raw(), 32, 32).ok()
}

/// Hide the window to the tray (creating the tray icon the first time). The tray menu is rebuilt each time with Play
/// entries for the most recently played instances, so a game starts from the tray without opening the window.
pub fn hide_to_tray(ui: &AppWindow, paths: &Paths) {
    let menu = tray_menu(ui);
    TRAY.with(|t| {
        if let Some(icon) = t.borrow().as_ref() { icon.set_menu(Some(Box::new(menu))); return; }
        let mut b = tray_icon::TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Nether Client");
        if let Some(i) = tray_icon_image(paths) { b = b.with_icon(i); }
        if let Ok(icon) = b.build() {
            tray_icon::menu::MenuEvent::set_event_handler(Some(move |e: tray_icon::menu::MenuEvent| {
                let act = TRAY_ACTS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(id, _)| *id == e.id).map(|(_, a)| a.clone());
                match act {
                    Some(TrayAct::Quit) => on_ui(|_| { let _ = slint::quit_event_loop(); }),
                    Some(TrayAct::Show) => on_ui(crate::prefs::show),
                    Some(TrayAct::Play(name)) => on_ui(move |ui| ui.global::<Backend>().invoke_play(name.as_str().into())),
                    None => {}
                }
            }));
            tray_icon::TrayIconEvent::set_event_handler(Some(|e: tray_icon::TrayIconEvent| {
                if let tray_icon::TrayIconEvent::DoubleClick { .. } | tray_icon::TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. } = e { on_ui(crate::prefs::show); }
            }));
            *t.borrow_mut() = Some(icon);
        }
    });
    TRAY_UI.with(|w| *w.borrow_mut() = Some(ui.as_weak()));
    let _ = ui.hide();
    went_to_tray();
}

#[derive(Clone)]
enum TrayAct { Show, Quit, Play(String) }
/// What each tray menu item does (menu events arrive on the tray's thread with only the item id).
static TRAY_ACTS: std::sync::Mutex<Vec<(tray_icon::menu::MenuId, TrayAct)>> = std::sync::Mutex::new(Vec::new());

/// "Play <instance>" for the three most recently played instances (not running or starting), then Show and Quit.
fn tray_menu(ui: &AppWindow) -> tray_icon::menu::Menu {
    use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
    let menu = Menu::new();
    let mut acts = vec![];
    let mut recent: Vec<_> = ui.global::<Backend>().get_instances().iter().filter(|i| !i.running && !i.starting).collect();
    recent.sort_by_key(|i| std::cmp::Reverse(i.last_ts));
    for i in recent.iter().take(3) {
        let item = MenuItem::new(format!("Play {} ({})", i.name, i.ver), true, None);
        acts.push((item.id().clone(), TrayAct::Play(i.name.to_string())));
        let _ = menu.append(&item);
    }
    if !acts.is_empty() { let _ = menu.append(&PredefinedMenuItem::separator()); }
    let show = MenuItem::new("Show Nether Client", true, None);
    let quit = MenuItem::new("Quit", true, None);
    acts.push((show.id().clone(), TrayAct::Show));
    acts.push((quit.id().clone(), TrayAct::Quit));
    let _ = menu.append_items(&[&show, &quit]);
    *TRAY_ACTS.lock().unwrap_or_else(|e| e.into_inner()) = acts;
    menu
}

/// The window is hidden: once it has let go of its frame buffers, give freed memory back to the OS and empty the working
/// set, so the launcher sits in the tray at a few MB. Everything comes back on its own when the window shows again.
pub fn went_to_tray() {
    slint::Timer::single_shot(std::time::Duration::from_millis(400), || {
        crate::alloc::release();
        nether_core::platform::trim_memory();
    });
}

/// Bring the window back (from the tray or minimized) and to the front.
pub fn show(ui: &AppWindow) {
    let _ = ui.show();
    // a launcher that started in the tray creates its native window only now: give it the borderless frame
    crate::winchrome::borderless(ui.window());
    ui.window().set_minimized(false);
    crate::winchrome::to_front(ui.window());
}
