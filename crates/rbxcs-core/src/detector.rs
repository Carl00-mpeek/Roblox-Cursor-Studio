//! Roblox'un yüklü sürüm klasörlerini, hangi sürümün gerçekten çalıştığını ve her imleç
//! türünün Roblox içindeki dosya yolunu bulur. Diskte hiçbir şey DEĞİŞTİRİLMEZ.
//! Çalışan süreç doğrudan işletim sisteminden (Toolhelp + QueryFullProcessImageName) okunur.

use crate::config;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone)]
pub struct RobloxDir {
    /// Son değişiklik zamanı (ms, yalnızca sıralama için).
    pub mtime: f64,
    pub version: String,
    pub version_dir: PathBuf,
    pub cursor_dir: PathBuf,
    pub exe_path: PathBuf,
    pub has_executable: bool,
    pub is_running: bool,
}

/// ÖNEMLİ: Roblox'ta "ArrowCursor.png" aslında TIKLAMA (el) imlecidir;
/// "ArrowFarCursor.png" normal ok imlecidir.
pub const KINDS: [&str; 4] = ["arrow", "click", "text", "shiftlock"];

/// (tür, dosya adı) — sıra C# `Detector.Targets` ile aynı.
pub const TARGETS: [(&str, &str); 4] = [
    ("arrow", "ArrowFarCursor.png"),
    ("click", "ArrowCursor.png"),
    ("text", "IBeamCursor.png"),
    ("shiftlock", "MouseLockedCursor.png"),
];

pub const ROBLOX_PROCESS: &str = "RobloxPlayerBeta.exe";

pub fn target_file(kind: &str) -> Option<&'static str> {
    TARGETS.iter().find(|(k, _)| *k == kind).map(|(_, f)| *f)
}

pub fn kind_of_file(file: &str) -> Option<&'static str> {
    TARGETS.iter().find(|(_, f)| *f == file).map(|(k, _)| *k)
}

pub fn is_kind(kind: &str) -> bool {
    target_file(kind).is_some()
}

pub fn canvas_size(kind: &str) -> u32 {
    if kind == "shiftlock" { 32 } else { 64 }
}

/// Shift Lock imleci KeyboardMouse altında değil, doğrudan content\textures altındadır.
fn sub_dir(kind: &str) -> &'static [&'static str] {
    if kind == "shiftlock" {
        &["content", "textures"]
    } else {
        &["content", "textures", "Cursors", "KeyboardMouse"]
    }
}

pub fn cursor_path(dir: &RobloxDir, kind: &str) -> Option<PathBuf> {
    let file = target_file(kind)?;
    let mut p = dir.version_dir.clone();
    for s in sub_dir(kind) {
        p.push(s);
    }
    p.push(file);
    Some(p)
}

/// Çalışan RobloxPlayerBeta.exe'lerin tam yolları ve herhangi birinin çalışıp çalışmadığı.
pub fn running_executables() -> (Vec<PathBuf>, bool) {
    let procs = crate::win::processes_by_exe_name(ROBLOX_PROCESS);
    let any = !procs.is_empty();
    let paths = procs
        .into_iter()
        .filter_map(|(_, p)| p.map(PathBuf::from))
        .filter(|p| p.is_file())
        .collect();
    (paths, any)
}

pub fn is_roblox_running() -> bool {
    !crate::win::processes_by_exe_name(ROBLOX_PROCESS).is_empty()
}

fn norm_key(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

/// Öncelik: gerçekten çalışan sürüm > exe içeren sürüm > en yeni mtime.
pub fn roblox_dirs() -> Vec<RobloxDir> {
    let mut out = Vec::new();
    let Some(local) = config::local_app_data_dir() else { return out };
    let root = local.join("Roblox").join("Versions");
    let Ok(rd) = fs::read_dir(&root) else { return out };

    let running: HashSet<String> = running_executables()
        .0
        .iter()
        .filter_map(|p| p.parent().map(norm_key))
        .collect();

    for entry in rd.flatten() {
        let version_dir = entry.path();
        if !version_dir.is_dir() {
            continue;
        }
        let cursor_dir = version_dir.join("content").join("textures").join("Cursors").join("KeyboardMouse");
        if !cursor_dir.is_dir() {
            continue;
        }
        let exe_path = version_dir.join(ROBLOX_PROCESS);
        let mtime = fs::metadata(&version_dir)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as f64)
            .unwrap_or(0.0);
        out.push(RobloxDir {
            mtime,
            version: entry.file_name().to_string_lossy().into_owned(),
            is_running: running.contains(&norm_key(&version_dir)),
            has_executable: exe_path.is_file(),
            version_dir,
            cursor_dir,
            exe_path,
        });
    }

    out.sort_by(|a, b| {
        b.is_running
            .cmp(&a.is_running)
            .then(b.has_executable.cmp(&a.has_executable))
            .then(b.mtime.total_cmp(&a.mtime))
    });
    out
}

pub fn current() -> Option<RobloxDir> {
    roblox_dirs().into_iter().next()
}
