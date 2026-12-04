//! The Nether client is a Fabric mod (`id: "nether"`, one jar for every supported game version, no Fabric API needed),
//! installed into `mods/` like any other mod. The launcher bundles no client and injects nothing: a profile whose
//! `mods/` holds an enabled copy gets `config/nether/link.json` written right before each launch (the contract in
//! github.com/clapbxt/nether-agent `docs/link.md`); any other profile is plain Minecraft.
//!
//! [`ensure`] only runs once per profile, to move a profile made before 0.5 (when the launcher injected the client
//! as a Java agent) onto the mod. Where the jar comes from, newest first:
//! 1. the Modrinth project (`SLUGS`), accepted only when its source link is the client repo, verified by Modrinth's
//!    sha512 like every mod;
//! 2. the client repo's GitHub releases (`nether-fabric-<version>.jar`), checked against the sha256 digest GitHub
//!    lists for the asset;
//! 3. the copy already in `mods/` (offline).
//!
//! No build for the profile's game version = `ensure` returns None and the profile plays without the client.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use reqwest::blocking::Client;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::launch::Loader;
use crate::paths::Paths;

/// The mod id in its fabric.mod.json.
pub const MOD_ID: &str = "nether";
/// The mod's Modrinth project id (slug `nether-client`); New instance > Modded pins it first in the mods list.
pub const MODRINTH_ID: &str = "Hag4YQYI";
/// The public repo the mod is built from (its GitHub releases carry the jars too).
pub const CLIENT_REPO: &str = "clapbxt/nether-agent";
/// `nether-media.exe` (crates/media, built by build.rs): the mod's now-playing helper, pointed to by link.json.
static MEDIA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/nether-media.exe"));
/// Modrinth slugs the project may have (the first that exists and points at the client repo wins).
const SLUGS: &[&str] = &["nether", "nether-client"];
/// A project or release must come from here.
const SOURCE: &str = "github.com/clapbxt/nether-agent";
/// The link.json spec version this launcher writes.
pub const LINK_VERSION: u32 = 1;

/// Loaders that run the mod (Quilt runs Fabric mods).
pub fn runs_mod(l: Loader) -> bool { matches!(l, Loader::Fabric | Loader::Quilt | Loader::LegacyFabric) }

/// The client's config shared by every instance (link.json `config`); the mod edits it in game (Right Shift).
pub fn global_config(paths: &Paths) -> PathBuf { paths.root.join("client").join("global.json") }

/// The now-playing helper in the launcher's own data folder (link.json `media`). Windows only; None when this build
/// carries no helper.
pub fn media_exe(paths: &Paths) -> Option<PathBuf> {
    if !cfg!(windows) || MEDIA.is_empty() { return None; }
    let p = paths.root.join("client").join("nether-media.exe");
    if std::fs::read(&p).ok().as_deref() != Some(MEDIA) {
        std::fs::create_dir_all(p.parent()?).ok()?;
        std::fs::write(&p, MEDIA).ok()?;
    }
    Some(p)
}

/// The profile's `mods/` holds an enabled copy of the mod: it gets a link.json and the launcher checks in for it.
pub fn active(game_dir: &Path) -> bool { installed(&game_dir.join("mods")).iter().any(|(_, on)| *on) }

/// (mod id, version, supported game versions) from a jar's fabric.mod.json. An empty list = any version.
fn jar_info(p: &Path) -> Option<(String, String, Vec<String>)> {
    let f = std::fs::File::open(p).ok()?;
    let mut z = zip::ZipArchive::new(f).ok()?;
    let mut s = String::new();
    z.by_name("fabric.mod.json").ok()?.take(256 * 1024).read_to_string(&mut s).ok()?;
    let v: Value = serde_json::from_str(&s).ok()?;
    let mc = match &v["depends"]["minecraft"] {
        Value::String(x) => vec![x.clone()],
        Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        _ => vec![],
    };
    Some((v["id"].as_str()?.to_string(), v["version"].as_str().unwrap_or_default().to_string(), mc))
}

/// True when a fabric.mod.json game-version list admits `mc` (exact entries; a range or wildcard counts as yes).
fn admits(list: &[String], mc: &str) -> bool {
    list.is_empty() || list.iter().any(|x| x == mc || x.contains(['*', '>', '<', '~', '^', ' ']))
}

/// Copies of the mod in `mods/`: (path, enabled).
fn installed(mods: &Path) -> Vec<(PathBuf, bool)> {
    let Ok(rd) = std::fs::read_dir(mods) else { return vec![] };
    rd.flatten().filter_map(|e| {
        let p = e.path();
        let n = p.file_name()?.to_str()?.to_string();
        let on = n.ends_with(".jar");
        if !on && !n.ends_with(".jar.disabled") { return None; }
        let (id, _, _) = jar_info(&p)?;
        (id == MOD_ID).then_some((p, on))
    }).collect()
}

/// Turn the mod off (renamed to `.jar.disabled`, like the Mods page does).
#[cfg(test)]
fn disable(game_dir: &Path) {
    for (p, on) in installed(&game_dir.join("mods")) {
        if on { let _ = std::fs::rename(&p, PathBuf::from(format!("{}.disabled", p.display()))); }
    }
}

/// A build of the mod that can be installed: where from and how to check it.
struct Build { version: String, file: String, url: String, sha512: Option<String>, sha256: Option<String> }

/// The newest Modrinth version of the mod for `mc`, from a project whose source link is the client repo.
fn modrinth_build(c: &Client, mc: &str, legacy: bool) -> Option<Build> {
    const API: &str = "https://api.modrinth.com/v2";
    let ttl = Duration::from_secs(30 * 60);
    for slug in SLUGS {
        let Ok(p) = crate::download::get_cached(c, &format!("{API}/project/{slug}"), &[], ttl) else { continue };
        if !p["source_url"].as_str().is_some_and(|u| u.contains(SOURCE)) { continue; }
        let id = p["id"].as_str()?.to_string();
        let loaders = if legacy { json!(["legacy-fabric", "fabric"]) } else { json!(["fabric"]) };
        let q = [("game_versions", json!([mc]).to_string()), ("loaders", loaders.to_string())];
        let vs = crate::download::get_cached(c, &format!("{API}/project/{id}/version"), &q, ttl).ok()?;
        let v = vs.as_array()?.first()?;
        let files = v["files"].as_array()?;
        let f = files.iter().find(|f| f["primary"].as_bool().unwrap_or(false)).or_else(|| files.first())?;
        return Some(Build {
            version: v["version_number"].as_str().unwrap_or_default().into(),
            file: f["filename"].as_str()?.into(),
            url: f["url"].as_str()?.into(),
            sha512: f["hashes"]["sha512"].as_str().map(String::from),
            sha256: None,
        });
    }
    None
}

/// Modrinth has a build of the mod for this game version + Modrinth loader ("fabric", "quilt"; Fabric 1.8.9 means
/// Legacy Fabric). Err = Modrinth couldn't be asked. New instance > Modded shows its pinned row only when this is true.
pub fn build_for(c: &Client, mc: &str, loader: &str) -> Result<bool> {
    let loaders = match loader { "quilt" => json!(["quilt", "fabric"]), _ => json!(["fabric", "legacy-fabric"]) };
    let q = [("game_versions", json!([mc]).to_string()), ("loaders", loaders.to_string())];
    let vs = crate::download::get_cached(c, &format!("https://api.modrinth.com/v2/project/{MODRINTH_ID}/version"), &q, Duration::from_secs(30 * 60))?;
    Ok(vs.as_array().is_some_and(|a| !a.is_empty()))
}

/// The Fabric jar of the newest client release on GitHub (`nether-fabric-<version>.jar`).
fn github_build(c: &Client) -> Option<Build> {
    let r = crate::download::get_cached(c, &format!("https://api.github.com/repos/{}/releases/latest", CLIENT_REPO), &[], Duration::from_secs(30 * 60)).ok()?;
    let a = r["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.starts_with("nether-fabric-") && n.ends_with(".jar")))?;
    let file = a["name"].as_str()?.to_string();
    let url = a["browser_download_url"].as_str()?.to_string();
    if !url.starts_with(&format!("https://github.com/{}/releases/download/", CLIENT_REPO)) { return None; }
    Some(Build {
        version: file.trim_start_matches("nether-fabric-").trim_end_matches(".jar").into(),
        file, url, sha512: None,
        sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(String::from),
    })
}

/// Download a build into the launcher's cache (`<data>/client/mod/`), checked against its hash. Reused when cached.
fn fetch(c: &Client, paths: &Paths, b: &Build) -> Result<PathBuf> {
    if !crate::download::safe_file_name(&b.file) { bail!("unsafe file name {}", b.file); }
    let dir = paths.root.join("client").join("mod");
    let dest = dir.join(&b.file);
    let ok = |bytes: &[u8]| {
        b.sha512.as_ref().is_none_or(|w| hex::encode(sha2::Sha512::digest(bytes)).eq_ignore_ascii_case(w))
            && b.sha256.as_ref().is_none_or(|w| hex::encode(Sha256::digest(bytes)).eq_ignore_ascii_case(w))
    };
    if std::fs::read(&dest).is_ok_and(|x| ok(&x)) { return Ok(dest); }
    let mut bytes = Vec::new();
    c.get(&b.url).send()?.error_for_status()?.take(64 << 20).read_to_end(&mut bytes)?;
    if !ok(&bytes) { bail!("{} doesn't match its published hash", b.file); }
    std::fs::create_dir_all(&dir)?;
    crate::store::write_atomic(&dest, &bytes)?;
    Ok(dest)
}

/// Make sure `game_dir/mods` holds a working copy of the mod for `mc`: the newest published build that supports it,
/// replacing older copies, or the copy already there when nothing newer can be reached. None = no build supports
/// this game version.
pub fn ensure(c: &Client, paths: &Paths, game_dir: &Path, mc: &str, loader: Loader) -> Option<PathBuf> {
    let mods = game_dir.join("mods");
    let have = installed(&mods);
    // a "Fabric" 1.8.9 / 1.12.2 profile runs on Legacy Fabric (launch::pre_fabric)
    let legacy = loader == Loader::LegacyFabric || crate::launch::pre_fabric(mc);
    let candidates = [modrinth_build(c, mc, legacy), github_build(c)];
    for b in candidates.into_iter().flatten() {
        // a copy of this exact build is already there: just make sure it is on
        if let Some((p, on)) = have.iter().find(|(p, _)| jar_info(p).is_some_and(|(_, v, _)| v == b.version)) {
            if admits(&jar_info(p).map(|i| i.2).unwrap_or_default(), mc) {
                return Some(if *on { p.clone() } else { enable(p) });
            }
            continue;
        }
        let Ok(src) = fetch(c, paths, &b) else { continue };
        if !jar_info(&src).is_some_and(|(id, _, list)| id == MOD_ID && admits(&list, mc)) { continue; }
        if std::fs::create_dir_all(&mods).is_err() { return None; }
        let dest = mods.join(&b.file);
        if std::fs::copy(&src, &dest).is_err() { continue; }
        for (p, _) in &have { if *p != dest { let _ = std::fs::remove_file(p); } }
        return Some(dest);
    }
    // offline, or nothing newer: an existing copy that supports this version
    have.iter().find(|(p, _)| jar_info(p).is_some_and(|(_, _, l)| admits(&l, mc))).map(|(p, on)| if *on { p.clone() } else { enable(p) })
}

fn enable(p: &Path) -> PathBuf {
    let s = p.display().to_string();
    let to = PathBuf::from(s.strip_suffix(".disabled").unwrap_or(&s));
    if std::fs::rename(p, &to).is_ok() { to } else { p.to_path_buf() }
}

/// What link.json says (see the module docs). Paths are absolute.
#[derive(Default)]
pub struct Link {
    pub instance: String,
    pub loader: String,
    pub config: PathBuf,
    pub instance_config: Option<PathBuf>,
    pub groups: Option<String>,
    /// player API ("" = capes and cosmetics off)
    pub api: String,
    pub content: String,
    pub cape_sums: Option<PathBuf>,
    pub cos_sums: Option<PathBuf>,
    /// Discord application id ("" = Discord status off)
    pub discord: String,
    pub dynfps: bool,
    pub media: Option<PathBuf>,
}

/// Write `<game_dir>/config/nether/link.json` (atomically) right before a launch.
pub fn write_link(game_dir: &Path, l: &Link) -> Result<()> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    let path = |p: &Path| p.display().to_string();
    let mut v = json!({
        "linkVersion": LINK_VERSION,
        "written": now,
        "launcher": env!("CARGO_PKG_VERSION"),
        "config": path(&l.config),
        "instanceConfig": l.instance_config.as_deref().map(path),
        "instance": l.instance,
        "loader": l.loader,
        "groups": l.groups.clone().unwrap_or_default(),
        "api": l.api,
        "content": l.content,
        "discord": l.discord,
        "dynfps": l.dynfps,
    });
    let o = v.as_object_mut().ok_or_else(|| anyhow!("link"))?;
    if let Some(p) = &l.cape_sums { o.insert("capeSums".into(), path(p).into()); }
    if let Some(p) = &l.cos_sums { o.insert("cosSums".into(), path(p).into()); }
    if let Some(p) = &l.media { o.insert("media".into(), path(p).into()); }
    let f = game_dir.join("config").join("nether").join("link.json");
    if let Some(d) = f.parent() { std::fs::create_dir_all(d)?; }
    crate::store::write_atomic(&f, serde_json::to_string_pretty(&v)?.as_bytes())?;
    Ok(())
}

/// A profile that no longer runs the mod: its link.json goes, so a mod copy started elsewhere doesn't follow it.
pub fn remove_link(game_dir: &Path) { let _ = std::fs::remove_file(game_dir.join("config").join("nether").join("link.json")); }

#[cfg(test)]
mod tests {
    use super::*;

    fn jar(dir: &Path, name: &str, id: &str, ver: &str, mc: Value) -> PathBuf {
        let p = dir.join(name);
        let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, json!({ "id": id, "version": ver, "depends": { "minecraft": mc } }).to_string().as_bytes()).unwrap();
        z.finish().unwrap();
        p
    }

    #[test]
    fn finds_and_disables_the_mod_only() {
        let d = std::env::temp_dir().join(format!("nether-clientmod-{}", std::process::id()));
        let mods = d.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        jar(&mods, "nether-fabric-1.0.4.jar", "nether", "1.0.4", json!(["1.21.11", "1.8.9"]));
        jar(&mods, "sodium.jar", "sodium", "0.6", json!("1.21.11"));
        let found = installed(&mods);
        assert_eq!(found.len(), 1);
        assert!(found[0].1);
        assert_eq!(jar_info(&found[0].0).unwrap().2, vec!["1.21.11".to_string(), "1.8.9".to_string()]);
        disable(&d);
        assert!(mods.join("nether-fabric-1.0.4.jar.disabled").exists() && mods.join("sodium.jar").exists());
        let back = enable(&mods.join("nether-fabric-1.0.4.jar.disabled"));
        assert!(back.ends_with("nether-fabric-1.0.4.jar") && back.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn game_version_lists() {
        let l = vec!["1.21.11".to_string(), "26.3".to_string()];
        assert!(admits(&l, "26.3") && !admits(&l, "1.21.10"));
        assert!(admits(&[], "1.20.1"));
        assert!(admits(&[">=1.20".to_string()], "1.21.4"));
    }

    #[test]
    fn link_has_the_contract_keys() {
        let d = std::env::temp_dir().join(format!("nether-link-{}", std::process::id()));
        write_link(&d, &Link { instance: "Survival".into(), loader: "Fabric".into(), config: d.join("global.json"), api: "https://api".into(), ..Default::default() }).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(d.join("config/nether/link.json")).unwrap()).unwrap();
        assert_eq!(v["linkVersion"], 1);
        assert!(v["written"].as_u64().unwrap() > 1_700_000_000_000);
        assert_eq!(v["instance"], "Survival");
        assert!(v["instanceConfig"].is_null() && v.get("media").is_none());
        remove_link(&d);
        assert!(!d.join("config/nether/link.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
