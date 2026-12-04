//! Settings page pieces that are not plain prefs: Java per major version, launcher folders, the look
//! (the look itself is look.rs), removing saved accounts, and the update check
//! against GitHub releases (silent when there is no release yet or no connection).
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nether_core::java::{self, Source};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{prefs, show_toast, ui_do, AppWindow, Backend, JavaRt, Link, Shared};

/// Java majors the launcher uses and the game versions that want each.
const MAJORS: [(u32, &str); 4] = [(8, "Minecraft 1.16.5 and older"), (17, "Minecraft 1.17 to 1.20.4"), (21, "Minecraft 1.20.5 to 1.21.11"), (25, "Minecraft 26.1 and newer")];

fn java_rows(sh: &Shared) -> Vec<JavaRt> {
    MAJORS.iter().map(|(m, games)| {
        let src = java::which(&sh.paths, *m);
        let ready = src != Source::Missing;
        let (sub, custom) = match src {
            Source::Custom(p) => (p.display().to_string(), true),
            Source::Downloaded(_) => ("Downloaded by Nether Client".into(), false),
            Source::System(p) => (format!("Installed: {}", p.display()), false),
            Source::Missing => ("Downloads automatically the first time a game needs it".into(), false),
        };
        JavaRt { major: *m as i32, title: format!("Java {m} · {games}").into(), sub: sub.into(), custom, ready }
    }).collect()
}

/// Java rows are found on a worker (it looks through Program Files), never on the UI thread.
fn refresh_java(ui: &AppWindow, sh: &Arc<Shared>) {
    let (weak, sh) = (ui.as_weak(), sh.clone());
    std::thread::spawn(move || {
        let rows: Vec<(i32, String, String, bool, bool)> = java_rows(&sh).into_iter().map(|r| (r.major, r.title.to_string(), r.sub.to_string(), r.custom, r.ready)).collect();
        ui_do(&weak, move |ui| {
            crate::setup::java_notes(ui, &rows);
            ui.global::<Backend>().set_javas(ModelRc::new(VecModel::from(rows.into_iter().map(|(major, t, s, custom, ready)| JavaRt { major, title: t.into(), sub: s.into(), custom, ready }).collect::<Vec<_>>())));
        });
    });
}

fn open_dir(p: &Path) {
    let _ = std::fs::create_dir_all(p);
    let _ = std::process::Command::new("explorer").arg(p).spawn();
}

/// Running from an installed copy (Setup put it there next to its uninstaller), so updates can install themselves.
fn installed_copy() -> bool {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("Uninstall Nether Client.exe").exists())).unwrap_or(false)
}

/// A downloaded, signature-checked setup waiting to install (when the launcher closes, or RESTART NOW).
static READY: std::sync::Mutex<Option<nether_core::update::Ready>> = std::sync::Mutex::new(None);

/// UPDATE NOW was pressed before the download finished: install as soon as it is verified.
static WANT_INSTALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Install the verified update now and close; Setup relaunches the new version.
fn install_now(ui: &AppWindow, sh: &Arc<Shared>) {
    let b = ui.global::<Backend>();
    b.set_update_gate_busy(true);
    if apply_pending_update(true) { let _ = slint::quit_event_loop(); return; }
    b.set_update_gate_busy(false);
    b.set_update_state(2);
    show_toast(ui, sh, "Couldn't start the update. Try again");
}

/// Check GitHub for a newer release. An installed copy on an old version is gated (update now or exit) while the
/// signed setup downloads and verifies in the background. `manual` = from CHECK NOW / TRY AGAIN (toasts every result).
/// update-state: 0 checking, 1 up to date, 2 newer (manual download), 3 couldn't check, 4 ready to install, 5 downloading
pub fn check_updates(ui: &AppWindow, sh: &Arc<Shared>, manual: bool) {
    let b = ui.global::<Backend>();
    if matches!(b.get_update_state(), 4 | 5) && !manual { return; }
    if b.get_update_state() == 4 { return; }
    b.set_update_state(0);
    let installed = installed_copy();
    let (weak, sh) = (ui.as_weak(), sh.clone());
    std::thread::spawn(move || {
        let c = nether_core::download::client();
        let r = nether_core::update::latest(&c, env!("CARGO_PKG_VERSION"), crate::prefs::load(&sh.paths).beta);
        let done = |ui: &AppWindow| { WANT_INSTALL.store(false, std::sync::atomic::Ordering::Relaxed); ui.global::<Backend>().set_update_gate_busy(false); };
        match r {
            Ok(Some(rel)) if installed => {
                let ver = rel.version.clone();
                let v2 = ver.clone();
                ui_do(&weak, move |ui| { let b = ui.global::<Backend>(); b.set_update_state(5); b.set_update_ver(v2.as_str().into()); b.set_update_gate(true); });
                let d = nether_core::update::download(&c, &sh.paths, &rel);
                ui_do(&weak, move |ui| {
                    let b = ui.global::<Backend>();
                    b.set_update_url(rel.page.as_str().into());
                    match d {
                        Ok(p) => {
                            *READY.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
                            b.set_update_state(4);
                            if WANT_INSTALL.swap(false, std::sync::atomic::Ordering::Relaxed) { install_now(ui, &sh); }
                        }
                        Err(e) => {
                            crate::applog::line(&format!("update {ver}: {e:#}"));
                            b.set_update_state(2);
                            done(ui);
                        }
                    }
                });
            }
            Ok(Some(rel)) => ui_do(&weak, move |ui| {
                let b = ui.global::<Backend>();
                b.set_update_state(2);
                b.set_update_ver(rel.version.as_str().into());
                b.set_update_url(rel.page.as_str().into());
                show_toast(ui, &sh, &format!("Nether Client {} is available · Settings > Storage & About", rel.version));
            }),
            Ok(None) => ui_do(&weak, move |ui| { done(ui); ui.global::<Backend>().set_update_gate(false); ui.global::<Backend>().set_update_state(1); if manual { show_toast(ui, &sh, "You're on the newest version"); } }),
            Err(e) => ui_do(&weak, move |ui| {
                crate::applog::line(&format!("update check: {e:#}"));
                done(ui);
                // gated and the retry couldn't reach GitHub: stay gated (TRY AGAIN shows)
                let gated = ui.global::<Backend>().get_update_gate();
                ui.global::<Backend>().set_update_state(if gated { 2 } else if manual { 3 } else { 1 });
                if manual { show_toast(ui, &sh, "Couldn't check for updates"); }
            }),
        }
    });
}

/// Hand a ready update to Setup, which waits for this launcher to exit, installs it, and (relaunch) starts it again.
pub fn apply_pending_update(relaunch: bool) -> bool {
    let Some(ready) = READY.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
    // it waited in a user-writable folder: check the signature again right before running it
    if let Err(e) = nether_core::update::check(&ready) { crate::applog::line(&format!("update not installed: {e:#}")); return false; }
    let setup = ready.path;
    let pid = std::process::id().to_string();
    let mut args = vec!["--update", "--pid", pid.as_str()];
    if relaunch { args.push("--relaunch"); }
    match std::process::Command::new(&setup).args(&args).spawn() {
        Ok(_) => { crate::applog::line(&format!("installing update {}", setup.display())); true }
        Err(e) => { crate::applog::line(&format!("couldn't start the update: {e}")); false }
    }
}

/// Settings > Support: launcher version, Windows, memory, Java runtimes, instances, the end of the launcher log,
/// to the clipboard for a bug report (user folder and tokens removed).
pub fn copy_sysinfo(ui: &AppWindow, sh: &Arc<Shared>) {
    let (weak, sh) = (ui.as_weak(), sh.clone());
    std::thread::spawn(move || {
        let mut s = format!("Nether Client {}\n", env!("CARGO_PKG_VERSION"));
        let ver = std::process::Command::new("cmd").args(["/C", "ver"]).output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        s += &format!("OS: {} {} {ver}\nRAM: {} GB\n", std::env::consts::OS, std::env::consts::ARCH, nether_core::instances::system_ram_mb() / 1024);
        for (m, _) in MAJORS {
            s += &format!("Java {m}: {}\n", match java::which(&sh.paths, m) { Source::Custom(p) => format!("custom {}", p.display()), Source::Downloaded(_) => "downloaded".into(), Source::System(p) => format!("system {}", p.display()), Source::Missing => "not installed".into() });
        }
        for d in nether_core::instances::load(&sh.paths).unwrap_or_default() {
            s += &format!("Instance: {} · {} · {} · {} mods · {} GB\n", d.name, d.version, d.loader, nether_core::instances::mod_files(&sh.paths, &d.name).len(), d.ram_gb);
        }
        let log = std::fs::read_to_string(crate::applog::file()).unwrap_or_default();
        let tail: Vec<&str> = log.lines().rev().take(60).collect();
        s += "\nLauncher log (last lines):\n";
        s += &tail.into_iter().rev().collect::<Vec<_>>().join("\n");
        let text = crate::instpage::redact(&s, &sh);
        ui_do(&weak, move |ui| {
            let ok = arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok();
            show_toast(ui, &sh, if ok { "System info copied. Paste it into your bug report" } else { "Couldn't copy to the clipboard" });
        });
    });
}

/// Terms of Service and Privacy Policy: ask for them before anything else when this version wasn't accepted yet (the
/// installer's accept counts). Snapshots skip it unless NC_SNAP_TERMS is set.
fn terms(ui: &AppWindow, sh: &Arc<Shared>, snapshot: bool) {
    let b = ui.global::<Backend>();
    b.set_terms_url(prefs::TERMS_URL.into());
    let p = prefs::load(&sh.paths);
    let shot = std::env::var_os("NC_SNAP_TERMS").is_some();
    b.set_terms_again(!p.terms.is_empty() || std::env::var("NC_SNAP_TERMS").is_ok_and(|v| v == "2"));
    b.set_terms_open(if snapshot { shot } else { p.terms != prefs::TERMS_VERSION });
    let s2 = sh.clone();
    let weak = ui.as_weak();
    b.on_terms_accept(move || {
        let mut p = prefs::load(&s2.paths);
        p.terms = prefs::TERMS_VERSION.into();
        if let Err(e) = prefs::save(&s2.paths, &p) { crate::applog::line(&format!("saving the terms accept: {e:#}")); }
        if let Some(ui) = weak.upgrade() { ui.global::<Backend>().set_terms_open(false); }
    });
    b.on_terms_exit(|| { let _ = slint::quit_event_loop(); });
}

pub fn init(ui: &AppWindow, sh: Arc<Shared>) {
    terms(ui, &sh, cfg!(feature = "dev") && std::env::args().any(|a| a == "--snapshot"));
    let b = ui.global::<Backend>();
    refresh_java(ui, &sh);
    let root = sh.paths.root.clone();
    let folders = [("Data folder", root.clone()), ("Instances", sh.paths.instances()), ("Java runtimes", sh.paths.runtimes())];
    b.set_folders(ModelRc::new(VecModel::from(folders.iter().map(|(k, p)| Link { k: (*k).into(), url: p.display().to_string().into() }).collect::<Vec<_>>())));
    b.on_open_path(move |p| {
        let p = PathBuf::from(p.as_str());
        // only the launcher's own folders
        if p.starts_with(&root) { open_dir(&p); }
    });
    {
        // custom themes: <data>/themes/*.json (look.rs), with a note on the format the first time
        let dir = sh.paths.root.join("themes");
        b.on_open_themes(move || {
            let _ = std::fs::create_dir_all(&dir);
            let note = dir.join("README.txt");
            if !note.exists() {
                let _ = std::fs::write(&note, "Custom themes for Nether Client. Each .json file here is one theme; restart the launcher (or reopen Settings) to see it.\r\n\r\n{ \"name\": \"My theme\", \"dark\": true, \"base\": \"#101418\", \"accent\": \"#3FA7FF\", \"corners\": 1 }\r\n\r\nname: shown in the picker (launcher and in game)\r\ndark: true for a dark theme, false for a light one\r\nbase: the background colour; panels, lines and text are made from it\r\naccent (optional): replaces your accent colour while the theme is on\r\ncorners (optional): 0 sharp, 1 default, 2 round\r\n");
            }
            open_dir(&dir);
        });
    }
    {
        let (weak, sh) = (ui.as_weak(), sh.clone());
        b.on_java_pick(move |major| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(f) = rfd::FileDialog::new().add_filter("Java", &["exe"]).set_title(format!("Choose javaw.exe for Java {major}")).pick_file() else { return };
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            if name != "javaw.exe" && name != "java.exe" { show_toast(&ui, &sh, "Couldn't use that file: pick javaw.exe or java.exe from a Java bin folder"); return; }
            if let Some(found) = java::exe_major(&f).filter(|m| *m != major as u32) { show_toast(&ui, &sh, &format!("Couldn't use it: that is Java {found}, not Java {major}")); return; }
            match java::set_custom(&sh.paths, major as u32, Some(&f)) {
                Ok(()) => { refresh_java(&ui, &sh); show_toast(&ui, &sh, &format!("Java {major} set")); }
                Err(e) => show_toast(&ui, &sh, &format!("Couldn't save: {e}")),
            }
        });
    }
    {
        let (weak, sh) = (ui.as_weak(), sh.clone());
        b.on_java_reset(move |major| {
            let Some(ui) = weak.upgrade() else { return };
            match java::set_custom(&sh.paths, major as u32, None) {
                Ok(()) => { refresh_java(&ui, &sh); show_toast(&ui, &sh, &format!("Java {major} is automatic again")); }
                Err(e) => show_toast(&ui, &sh, &format!("Couldn't save: {e}")),
            }
        });
    }
    {
        let (weak, sh) = (ui.as_weak(), sh.clone());
        b.on_remove_account(move |uuid| {
            let Some(ui) = weak.upgrade() else { return };
            let name = nether_core::auth::accounts(&sh.paths).list.iter().find(|a| a.uuid == uuid.as_str()).map(|a| a.name.clone()).unwrap_or_default();
            match nether_core::auth::remove(&sh.paths, &uuid) {
                Ok(()) => { crate::show_accounts(&ui, &sh); show_toast(&ui, &sh, &format!("Removed {name} from this PC")); }
                Err(e) => show_toast(&ui, &sh, &format!("Couldn't remove the account: {e}")),
            }
        });
    }
    {
        let (weak, sh) = (ui.as_weak(), sh.clone());
        b.on_check_updates(move || if let Some(ui) = weak.upgrade() { check_updates(&ui, &sh, true) });
        b.on_update_restart(|| { if apply_pending_update(true) { let _ = slint::quit_event_loop(); } });
    }
    {
        let (weak, sh) = (ui.as_weak(), sh.clone());
        b.on_update_now(move || {
            let Some(ui) = weak.upgrade() else { return };
            let b = ui.global::<Backend>();
            match b.get_update_state() {
                4 => install_now(&ui, &sh),
                5 => { WANT_INSTALL.store(true, std::sync::atomic::Ordering::Relaxed); b.set_update_gate_busy(true); }
                _ => { WANT_INSTALL.store(true, std::sync::atomic::Ordering::Relaxed); b.set_update_gate_busy(true); check_updates(&ui, &sh, true); }
            }
        });
        b.on_update_exit(|| { let _ = slint::quit_event_loop(); });
    }
}

#[cfg(test)]
mod tests {
    use nether_core::update::newer;

    #[test]
    fn compares_versions() {
        assert!(newer("v0.2.0", "0.1.0") && newer("0.1.1", "0.1.0") && newer("1.0", "0.9.9"));
        assert!(!newer("v0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0") && !newer("", "0.1.0"));
        assert!(newer("v0.2.0-beta", "0.1.0"));
    }
}
