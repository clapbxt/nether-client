//! Themes (design v9, see the vault's Design.md): a theme is `{ name, dark, base, accent?, corners? }` and every
//! surface, line and text colour is generated from its base tint, so built-in and custom themes share one code path.
//! The launcher is the theme authority: it pushes the palette into the Slint `Theme` global and writes every theme it
//! knows, resolved, into the global client.json so the in-game client draws the same colours and offers the same list.
//! Custom themes are plain JSON files in `<data>/themes/*.json` (open formats).
use std::path::Path;

use serde::Deserialize;
use slint::{Color, ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, Backend, Theme, ThemeSpec};

/// Accent presets: base, bright, deep, text on dark, pressed, PLAY plate (same order as the Settings swatches).
pub const ACCENTS: [[u32; 6]; 5] = [
    [0xF76A05, 0xFF9A2E, 0x8F3A02, 0xFFAA66, 0xD65A04, 0x4A2002], // fire (the logo's orange; default)
    [0xE5372D, 0xFF6157, 0x9E1F18, 0xFF8A82, 0xC42A21, 0x4A1210], // racing red
    [0x22A845, 0x3DDC6A, 0x146B2B, 0x7BE89A, 0x1B8A39, 0x0B3816], // acid
    [0x1F6FEB, 0x4C8DFF, 0x123F86, 0x8AB4FF, 0x1A5DC7, 0x0A2148], // cobalt
    [0x8B3DFF, 0xA66BFF, 0x4F1F99, 0xC4A1FF, 0x7330D9, 0x26104A], // violet
];
pub const ACCENT_NAMES: [&str; 5] = ["Fire", "Racing red", "Acid", "Cobalt", "Violet"];

/// One theme. `accent` / `corners` set by a custom theme file override the user's own picks while it is active.
#[derive(Clone, Debug, Deserialize)]
pub struct Def {
    pub name: String,
    #[serde(default = "yes")]
    pub dark: bool,
    #[serde(deserialize_with = "hex")]
    pub base: u32,
    #[serde(default, deserialize_with = "hex_opt")]
    pub accent: Option<u32>,
    #[serde(default)]
    pub corners: Option<i32>,
    /// How surfaces are built, not only their colours: solid, glass, blocky, neon.
    #[serde(default)]
    pub style: Style,
    /// Glass only: an image file shown (blurred) behind every page; none = the Nether banner.
    #[serde(default)]
    pub wallpaper: Option<String>,
}
fn yes() -> bool { true }

/// Theme style (design v9): what the surfaces are made of.
/// - Solid: opaque plates, small radii, a 2 px bevel lip under solid buttons (the default look).
/// - Glass: Liquid-Glass-like. Translucent plates over a blurred, veiled wallpaper, a bright specular rim on the top
///   edge, capsule pills and doubled radii, no bevel (Apple WWDC25: translucent material tinted by what is behind it,
///   specular highlights; the "clear" variant adds a dimming layer over busy content).
/// - Blocky: Minecraft-like. Square corners, Nether Pixel on buttons, a deep 4 px bevel and a lit top edge.
/// - Neon: near-black surfaces, accent-tinted hairlines and an accent glow around solid buttons, pills and switches.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Style { #[default] Solid, Glass, Blocky, Neon }

impl Style {
    pub fn index(self) -> i32 { match self { Style::Solid => 0, Style::Glass => 1, Style::Blocky => 2, Style::Neon => 3 } }
    pub fn name(self) -> &'static str { match self { Style::Solid => "solid", Style::Glass => "glass", Style::Blocky => "blocky", Style::Neon => "neon" } }
}
fn hex<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let s = String::deserialize(d)?;
    parse_hex(&s).ok_or_else(|| serde::de::Error::custom(format!("not a colour: {s}")))
}
fn hex_opt<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.and_then(|s| parse_hex(&s)))
}

/// "#RRGGBB" (or "RRGGBB") to 0xRRGGBB.
pub fn parse_hex(s: &str) -> Option<u32> {
    let h = s.trim().trim_start_matches('#');
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten()
}

fn def(name: &str, dark: bool, base: u32) -> Def { Def { name: name.into(), dark, base, accent: None, corners: None, style: Style::Solid, wallpaper: None } }
fn styled(name: &str, dark: bool, base: u32, style: Style, accent: Option<u32>) -> Def { Def { style, accent, ..def(name, dark, base) } }

/// Built-in themes, in picker order. The first two are the v8 Nether Dark / Light (kept exact).
pub fn builtins() -> Vec<Def> {
    vec![
        def("Nether Dark", true, 0x0F0F11),
        def("Nether Light", false, 0xEEEEF1),
        def("Midnight", true, 0x0B0E14),
        def("OLED", true, 0x000000),
        def("Crimson", true, 0x140C0C),
        def("Warped", true, 0x0A1312),
        def("Paper", false, 0xF3EFE8),
        styled("Liquid Glass", true, 0x080A12, Style::Glass, None),
        styled("Frost", false, 0xF2F5FA, Style::Glass, None),
        styled("Blocky", true, 0x1E1E1F, Style::Blocky, None),
        styled("Neon", true, 0x07060E, Style::Neon, Some(0xFF2BD6)),
    ]
}

/// Built-in themes plus valid files from `<root>/themes` (a file with a built-in's name is skipped).
pub fn all(root: &Path) -> Vec<Def> {
    let mut l = builtins();
    let Ok(rd) = std::fs::read_dir(root.join("themes")) else { return l };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))).collect();
    files.sort();
    for p in files {
        match std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<Def>(&s).map_err(|e| e.to_string())) {
            Ok(d) if !d.name.trim().is_empty() && !l.iter().any(|b| b.name.eq_ignore_ascii_case(&d.name)) => l.push(d),
            Ok(_) => {}
            Err(e) => crate::applog::line(&format!("theme {}: {e}", p.display())),
        }
    }
    l
}

// ---------------------------------------------------------------- colour maths (0xAARRGGBB / 0xRRGGBB)

fn ch(c: u32, s: u32) -> f32 { ((c >> s) & 255) as f32 }
fn rgb(r: f32, g: f32, b: f32) -> u32 { ((r.round().clamp(0.0, 255.0) as u32) << 16) | ((g.round().clamp(0.0, 255.0) as u32) << 8) | b.round().clamp(0.0, 255.0) as u32 }
/// Toward white by t (0..1).
fn lighten(c: u32, t: f32) -> u32 { rgb(ch(c, 16) + (255.0 - ch(c, 16)) * t, ch(c, 8) + (255.0 - ch(c, 8)) * t, ch(c, 0) + (255.0 - ch(c, 0)) * t) }
/// Toward black by t (0..1).
fn darken(c: u32, t: f32) -> u32 { rgb(ch(c, 16) * (1.0 - t), ch(c, 8) * (1.0 - t), ch(c, 0) * (1.0 - t)) }
fn a(alpha: u32, c: u32) -> u32 { (alpha << 24) | (c & 0xFFFFFF) }

/// Resolved surfaces: bg, s1, s2, s3, hairline, hairline2, text, dim, mut, ink, ice, glass, glass hairline, hover,
/// backdrop top tint, panel sheen, card shadow (ARGB), and whether it is a light theme.
pub struct Pal { pub c: [u32; 17], pub light: bool }

pub fn palette(d: &Def) -> Pal {
    // v8 values, exactly
    if d.name == "Nether Dark" {
        return Pal { c: [0xFF0F0F11, 0xF218181B, 0xFF202024, 0xFF2A2A30, 0x10FFFFFF, 0x21FFFFFF, 0xFFF4F4F5, 0xFFA1A1AA, 0xFF71717A, 0xFF0F0F11, 0xFFF4F4F5, 0xC718181B, 0x17FFFFFF, 0x0BFFFFFF, 0xFF17171B, 0x08FFFFFF, 0x66000000], light: false };
    }
    if d.name == "Nether Light" {
        return Pal { c: [0xFFEEEEF1, 0xF7FFFFFF, 0xFFF5F5F7, 0xFFE6E6EB, 0x12000000, 0x24000000, 0xFF18181B, 0xFF52525B, 0xFF8A8A93, 0xFFFFFFFF, 0xFF18181B, 0xD9FFFFFF, 0x14000000, 0x0A000000, 0xFFF9F9FB, 0x80FFFFFF, 0x1F000000], light: true };
    }
    let b = d.base & 0xFFFFFF;
    if d.style == Style::Glass {
        // translucent everything: the blurred wallpaper (Theme.wall) shows through every plate
        return if d.dark {
            Pal { c: [a(0x33, b), 0x1FFFFFFF, 0x1AFFFFFF, 0x2EFFFFFF, 0x26FFFFFF, 0x47FFFFFF, 0xFFFFFFFF, 0xCCFFFFFF, 0x8CFFFFFF, a(255, b), 0xFFFFFFFF, 0x1FFFFFFF, 0x33FFFFFF, 0x14FFFFFF, a(0x33, b), 0x2EFFFFFF, 0x59000000], light: false }
        } else {
            let tx = darken(b, 0.92);
            Pal { c: [a(0x40, b), 0x8CFFFFFF, 0x73FFFFFF, 0xB3FFFFFF, 0x1A000000, 0x29000000, a(255, tx), a(0xB3, tx), a(0x80, tx), 0xFFFFFFFF, a(255, tx), 0x8CFFFFFF, 0xB3FFFFFF, 0x0F000000, a(0x40, b), 0x99FFFFFF, 0x1F000000], light: true }
        };
    }
    if d.style == Style::Neon {
        // a generated dark palette with accent-tinted hairlines and no sheen
        let mut p = palette(&Def { style: Style::Solid, ..d.clone() });
        let acc = d.accent.unwrap_or(0xFF2BD6);
        p.c[4] = a(0x38, acc); p.c[5] = a(0x80, acc); p.c[12] = a(0x40, acc); p.c[15] = 0;
        return p;
    }
    if d.dark {
        // raised steps lighten the base by 3.7 / 7 / 11 %; text keeps a trace of the base's tint
        let (s1, s2, s3) = (lighten(b, 0.037), lighten(b, 0.07), lighten(b, 0.11));
        let tx = lighten(b, 0.955);
        Pal { c: [a(255, b), a(0xF2, s1), a(255, s2), a(255, s3), 0x10FFFFFF, 0x21FFFFFF, a(255, tx), a(255, lighten(b, 0.6)), a(255, lighten(b, 0.42)), a(255, b), a(255, tx), a(0xC7, s1), 0x17FFFFFF, 0x0BFFFFFF, a(255, lighten(b, 0.03)), 0x08FFFFFF, 0x66000000], light: false }
    } else {
        let tx = darken(b, 0.9);
        Pal { c: [a(255, b), a(0xF7, lighten(b, 1.0)), a(255, lighten(b, 0.5)), a(255, darken(b, 0.035)), 0x12000000, 0x24000000, a(255, tx), a(255, darken(b, 0.655)), a(255, darken(b, 0.42)), 0xFFFFFFFF, a(255, tx), a(0xD9, lighten(b, 1.0)), 0x14000000, 0x0A000000, a(255, lighten(b, 0.6)), 0x80FFFFFF, 0x1F000000], light: true }
    }
}

/// The six accent shades for a preset index, or generated from any colour.
pub fn accent(preset: i32, custom: Option<u32>) -> [u32; 6] {
    if let Some(c) = custom { return [c, lighten(c, 0.25), darken(c, 0.42), lighten(c, 0.4), darken(c, 0.13), darken(c, 0.7)]; }
    ACCENTS[preset.clamp(0, ACCENTS.len() as i32 - 1) as usize]
}

/// Radius for controls / panels / floating cards: Sharp, Default, Round.
pub fn radii(corners: i32) -> (f32, f32, f32) {
    match corners { 0 => (2.0, 3.0, 4.0), 2 => (8.0, 14.0, 20.0), _ => (5.0, 8.0, 12.0) }
}

/// Radii for a style: blocky is square whatever the corners say, glass doubles them (Liquid Glass is round).
pub fn style_radii(style: Style, corners: i32) -> (f32, f32, f32) {
    let (r1, r2, r3) = radii(corners);
    match style { Style::Blocky => (0.0, 0.0, 0.0), Style::Glass => (r1 * 2.0, r2 * 2.0, r3 * 2.0), _ => (r1, r2, r3) }
}

/// The blurred stage wallpaper for glass themes: the theme's image (or the Nether banner), shrunk, blurred, a little
/// more saturated. Made off the UI thread; small, because the window scales it up smoothly (more blur for free).
pub fn wallpaper_pixels(path: Option<&str>) -> Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>> {
    let img = match path {
        Some(p) => image::open(p).ok()?,
        None => image::load_from_memory(include_bytes!("../ui/assets/banner.jpg")).ok()?,
    };
    let small = img.resize_to_fill(384, 216, image::imageops::FilterType::Triangle).to_rgba8();
    let mut blurred = image::imageops::blur(&small, 9.0);
    for px in blurred.pixels_mut() {
        // saturate 30 %: glass picks up the colour of what is behind it
        let [r, g, b, _] = px.0;
        let l = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
        let sat = |c: u8| (l + (c as f32 - l) * 1.3).round().clamp(0.0, 255.0) as u8;
        px.0 = [sat(r), sat(g), sat(b), 255];
    }
    Some(slint::SharedPixelBuffer::clone_from_slice(blurred.as_raw(), blurred.width(), blurred.height()))
}

fn argb(c: u32) -> Color { Color::from_argb_u8((c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, c as u8) }
fn opaque(c: u32) -> Color { Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8) }

/// What the user picked (prefs): theme by name, accent preset or custom colour, corners, text size.
pub struct Choice<'a> { pub theme: &'a str, pub accent: i32, pub accent_hex: &'a str, pub corners: i32, pub text: i32 }

/// The theme a choice resolves to (unknown names fall back to Nether Dark) and its effective accent / corners.
pub fn resolve<'a>(list: &'a [Def], c: &Choice) -> (&'a Def, [u32; 6], i32) {
    let d = list.iter().find(|d| d.name.eq_ignore_ascii_case(c.theme)).unwrap_or(&list[0]);
    let acc = accent(c.accent, d.accent.or_else(|| parse_hex(c.accent_hex)));
    let corners = if d.style == Style::Blocky { 0 } else { d.corners.unwrap_or(c.corners).clamp(0, 2) };
    (d, acc, corners)
}

const TEXT_SCALES: [f32; 3] = [1.0, 1.1, 1.2];

/// Push the whole look into the Slint globals: surfaces, accent, radii, text size, and the picker list.
pub fn apply(ui: &AppWindow, list: &[Def], c: &Choice) {
    let (d, acc, corners) = resolve(list, c);
    let p = palette(d);
    let t = ui.global::<Theme>();
    let k = p.c;
    t.set_bg(argb(k[0])); t.set_s1(argb(k[1])); t.set_s2(argb(k[2])); t.set_s3(argb(k[3])); t.set_ln(argb(k[4])); t.set_ln2(argb(k[5]));
    t.set_tx(argb(k[6])); t.set_dim(argb(k[7])); t.set_mut(argb(k[8])); t.set_ink(argb(k[9])); t.set_ice(argb(k[10]));
    t.set_glass(argb(k[11])); t.set_glass_ln(argb(k[12])); t.set_hov(argb(k[13])); t.set_bg_top(argb(k[14])); t.set_sheen(argb(k[15])); t.set_shade(argb(k[16]));
    t.set_aura(if p.light || d.style == Style::Glass { 0.0 } else if d.base & 0xFFFFFF == 0 || d.style == Style::Blocky { 0.0 } else { 0.07 });
    let (r1, r2, r3) = style_radii(d.style, corners);
    t.set_r1(r1); t.set_r2(r2); t.set_r3(r3);
    t.set_light(p.light);
    t.set_style(d.style.index());
    t.set_square(d.style == Style::Blocky);
    t.set_disp(if d.style == Style::Blocky { "Nether Pixel" } else { "Barlow" }.into());
    t.set_bevel(match d.style { Style::Solid => 2.0, Style::Blocky => 4.0, _ => 0.0 });
    t.set_glow(if d.style == Style::Neon { 1.0 } else { 0.0 });
    t.set_rp(match d.style { Style::Glass => 15.0, Style::Blocky => 0.0, _ => 6.0 });
    t.set_rim(argb(match d.style { Style::Glass => if p.light { 0xCCFFFFFF } else { 0x59FFFFFF }, Style::Blocky => 0x24FFFFFF, _ => 0 }));
    t.set_veil(argb(match d.style { Style::Glass => if p.light { 0x80F4F6FA } else { 0x8C05060C }, Style::Blocky => 0x40000000, Style::Neon => 0x33000000, _ => 0 }));
    t.set_wall_on(d.style != Style::Solid);
    t.set_wall_px(d.style == Style::Blocky);
    if d.style != Style::Solid { load_wall(ui, Wall { style: d.style, path: d.wallpaper.clone(), base: d.base & 0xFFFFFF, accent: acc[0] }); }
    t.set_red(opaque(acc[0])); t.set_red2(opaque(acc[1])); t.set_red3(opaque(acc[2])); t.set_redtx_d(opaque(acc[3])); t.set_press(opaque(acc[4])); t.set_plate(opaque(acc[5]));
    t.set_ts(TEXT_SCALES[c.text.clamp(0, TEXT_SCALES.len() as i32 - 1) as usize]);
    let b = ui.global::<Backend>();
    let (_, r, _) = radii(corners);
    b.set_themes(ModelRc::new(VecModel::from(list.iter().map(|d| {
        let p = palette(d);
        let (name, sub) = d.name.split_once(' ').filter(|(n, _)| *n == "Nether").map(|(n, s)| (n.to_string(), s.to_string())).unwrap_or((d.name.clone(), String::new()));
        // glass tiles show their own glass over a hint of wallpaper colour, so they read as glass in the picker
        let bg = if d.style == Style::Glass { if p.light { 0xFFC9D6EA } else { 0xFF1B2440 } } else { p.c[0] | 0xFF000000 };
        let r = if d.style == Style::Blocky { 0.0 } else if d.style == Style::Glass { r * 2.0 } else { r };
        ThemeSpec { name: name.into(), sub: sub.into(), bg: argb(bg), panel: argb(if d.style == Style::Glass { p.c[3] } else { p.c[2] | 0xFF000000 }), line: argb(p.c[5]), text: argb(p.c[6]), r }
    }).collect::<Vec<_>>())));
    b.set_lp_theme(list.iter().position(|x| std::ptr::eq(x, d)).unwrap_or(0) as i32);
    b.set_accent_custom(opaque(acc[0]));
}

/// What the stage wallpaper is made from (glass: a blurred image; blocky: deepslate tiles; neon: a horizon grid).
#[derive(Clone, PartialEq)]
struct Wall { style: Style, path: Option<String>, base: u32, accent: u32 }

thread_local! {
    /// The wallpaper Theme.wall holds, so re-applying the look is free.
    static WALL: std::cell::RefCell<Option<Wall>> = const { std::cell::RefCell::new(None) };
}

/// Make the stage wallpaper on a worker and hand it to Theme.wall (once per look).
fn load_wall(ui: &AppWindow, w: Wall) {
    if WALL.with(|c| c.borrow().as_ref() == Some(&w)) { return; }
    WALL.with(|c| *c.borrow_mut() = Some(w.clone()));
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let px = match w.style {
            Style::Blocky => Some(deepslate(w.base)),
            Style::Neon => Some(grid(w.base, w.accent)),
            _ => wallpaper_pixels(w.path.as_deref()).or_else(|| wallpaper_pixels(None)),
        };
        if let Some(px) = px { crate::ui_do(&weak, move |ui| ui.global::<Theme>().set_wall(slint::Image::from_rgba8(px))); }
    });
}

/// Small deterministic noise (no rand dependency).
fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(0x27D4EB2D) ^ y.wrapping_mul(0x165667B1);
    h ^= h >> 15; h = h.wrapping_mul(0x85EBCA6B); h ^= h >> 13;
    h
}

/// Blocky backdrop: 16-px "deepslate" tiles of the base grey, each pixel a little lighter or darker, with a dark seam,
/// drawn tiny and scaled up pixelated (Theme.wall-px). 240 x 135 px = 15 x ~8 tiles.
fn deepslate(base: u32) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let (w, h) = (240u32, 135u32);
    let mut b = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    let px = b.make_mut_slice();
    for y in 0..h {
        for x in 0..w {
            let (tx, ty) = (x / 16, y / 16);
            let seam = x % 16 == 15 || y % 16 == 15;
            let n = hash(x / 2 + tx * 31, y / 2 + ty * 17) % 9;
            let tile = (hash(tx, ty) % 5) as f32 * 0.012;
            let c = if seam { darken(base, 0.18) } else { lighten(base, 0.02 + tile + n as f32 * 0.008) };
            px[(y * w + x) as usize] = slint::Rgba8Pixel { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8, a: 255 };
        }
    }
    b
}

/// Neon backdrop: a dark sky fading to the base, an accent glow on the horizon and a perspective floor grid.
fn grid(base: u32, accent: u32) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let (w, h) = (960u32, 540u32);
    let horizon = h as f32 * 0.7;
    let mut b = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    let px = b.make_mut_slice();
    let mix = |a: u32, b: u32, t: f32| rgb(ch(a, 16) + (ch(b, 16) - ch(a, 16)) * t, ch(a, 8) + (ch(b, 8) - ch(a, 8)) * t, ch(a, 0) + (ch(b, 0) - ch(a, 0)) * t);
    for y in 0..h {
        let fy = y as f32;
        for x in 0..w {
            let fx = x as f32 - w as f32 / 2.0;
            // horizon glow
            let glow = (-((fy - horizon) / 50.0).powi(2)).exp() * 0.32;
            let mut c = mix(base, accent, glow);
            if fy > horizon {
                // floor: lines converge to the centre of the horizon; rows get closer toward it
                let d = fy - horizon;
                let z = 9000.0 / d;
                let row = (z % 120.0) < 3.0 + 600.0 / z.max(1.0);
                let col = ((fx / d * 140.0).rem_euclid(140.0)) < 2.2;
                let fade = (d / (h as f32 - horizon)).min(1.0) * 0.8;
                if row || col { c = mix(c, accent, fade); }
            }
            px[(y * w + x) as usize] = slint::Rgba8Pixel { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8, a: 255 };
        }
    }
    b
}

/// The in-game side of the look, written to the global client.json: the active theme's name, the accent pair, corners
/// and every theme resolved ("#bg #s1 #s2 #s3 #ln #ln2 #tx #dim #mut #ov dark|light").
pub fn game_look(list: &[Def], c: &Choice) -> serde_json::Value {
    let (d, acc, corners) = resolve(list, c);
    let mut themes = serde_json::Map::new();
    for t in list {
        let pal = palette(t);
        let p = pal.c;
        let ov = if pal.light { 0xFF000000 } else { 0xFFFFFFFF };
        // in game there is no blur behind the menu: glass panels are tinted, see-through plates over the world
        let s1 = if t.style == Style::Glass { if pal.light { 0xB3F4F6FA } else { 0x8C0A0C14 } } else { p[1] | 0xFF000000 };
        let cols = [p[0] | 0xFF000000, s1, p[2], p[3], p[4], p[5], p[6], p[7], p[8], ov];
        let s: Vec<String> = cols.iter().map(|c| format!("#{c:08X}")).collect();
        themes.insert(t.name.clone(), format!("{} {} {}", s.join(" "), if pal.light { "light" } else { "dark" }, t.style.name()).into());
    }
    serde_json::json!({
        "theme": d.name,
        "accent": format!("#{:06X}", acc[0]),
        "accent2": format!("#{:06X}", acc[1]),
        "corners": corners,
        "themes": themes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_dark_matches_v8_steps() {
        // the generator lands within 10 levels per channel of the hand-tuned v8 Dark from the same base
        let p = palette(&def("x", true, 0x0F0F11)).c;
        let close = |a: u32, b: u32| (0..3).all(|s| (ch(a, s * 8) - ch(b, s * 8)).abs() <= 10.0);
        assert!(close(p[2], 0x202024) && close(p[3], 0x2A2A30) && close(p[6], 0xF4F4F5) && close(p[7], 0xA1A1AA));
    }

    #[test]
    fn custom_accent_and_files() {
        assert_eq!(parse_hex("#3fa7ff"), Some(0x3FA7FF));
        assert_eq!(parse_hex("nope"), None);
        let d: Def = serde_json::from_str(r##"{"name":"Mine","base":"#101418","accent":"#3FA7FF","corners":2}"##).unwrap();
        assert!(d.dark && d.base == 0x101418 && d.accent == Some(0x3FA7FF) && d.corners == Some(2));
        let list = vec![builtins().remove(0), d];
        let (r, acc, corners) = resolve(&list, &Choice { theme: "mine", accent: 0, accent_hex: "", corners: 1, text: 0 });
        assert!(r.name == "Mine" && acc[0] == 0x3FA7FF && corners == 2);
        let (r, _, _) = resolve(&list, &Choice { theme: "gone", accent: 0, accent_hex: "", corners: 1, text: 0 });
        assert_eq!(r.name, "Nether Dark");
    }

    #[test]
    fn game_look_lists_every_theme() {
        let list = builtins();
        let v = game_look(&list, &Choice { theme: "Paper", accent: 3, accent_hex: "", corners: 0, text: 0 });
        assert_eq!(v["theme"], "Paper");
        assert_eq!(v["accent"], "#1F6FEB");
        assert_eq!(v["themes"].as_object().unwrap().len(), list.len());
        assert!(v["themes"]["Paper"].as_str().unwrap().ends_with("light solid"));
        assert_eq!(v["themes"]["Nether Dark"].as_str().unwrap().split(' ').count(), 12);
        assert!(v["themes"]["Liquid Glass"].as_str().unwrap().ends_with("dark glass"));
        assert!(v["themes"]["Blocky"].as_str().unwrap().ends_with("blocky"));
    }

    /// WCAG relative luminance / contrast of two opaque colours.
    fn contrast(a: u32, b: u32) -> f32 {
        let lum = |c: u32| {
            let f = |v: f32| { let v = v / 255.0; if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
            0.2126 * f(ch(c, 16)) + 0.7152 * f(ch(c, 8)) + 0.0722 * f(ch(c, 0))
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn readable_text_in_every_opaque_theme() {
        // body text (tx) on panels and secondary text (dim) on cards meet WCAG AA (4.5:1); glass is judged over its
        // veil in snapshots instead (its plates are see-through)
        for d in builtins().iter().filter(|d| d.style != Style::Glass) {
            let p = palette(d).c;
            let (s1, s2) = (p[1] & 0xFFFFFF, p[2] & 0xFFFFFF);
            assert!(contrast(p[6] & 0xFFFFFF, s1) >= 7.0, "{}: text on panels {}", d.name, contrast(p[6] & 0xFFFFFF, s1));
            assert!(contrast(p[7] & 0xFFFFFF, s2) >= 4.5, "{}: dim text on cards {}", d.name, contrast(p[7] & 0xFFFFFF, s2));
        }
    }

    #[test]
    fn styles() {
        let list = builtins();
        let (d, _, corners) = resolve(&list, &Choice { theme: "Blocky", accent: 0, accent_hex: "", corners: 2, text: 0 });
        assert!(d.style == Style::Blocky && corners == 0);
        assert_eq!(style_radii(Style::Glass, 1), (10.0, 16.0, 24.0));
        let d: Def = serde_json::from_str(r##"{"name":"G","base":"#101418","style":"glass"}"##).unwrap();
        assert!(d.style == Style::Glass && palette(&d).c[1] >> 24 < 0x40);
        assert!(wallpaper_pixels(None).is_some_and(|b| b.width() == 384));
        assert_eq!(deepslate(0x1E1E1F).width(), 240);
        assert_eq!(grid(0x07060E, 0xFF2BD6).height(), 540);
    }
}
