//! Finding installed instrument plugins: CLAP (the standard folders, every `.clap` in them, every
//! instrument inside) and VST3 (see [`crate::vst3`]).

use std::path::{Path, PathBuf};

use clack_host::prelude::*;

/// Pulsar's ids for CLAP plugins are this plus the plugin's own id.
pub const ID_PREFIX: &str = "clap:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Clap,
    Vst3,
}

/// An instrument plugin installed on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    /// `clap:` or `vst3:`, and the plugin's own id.
    pub id: String,
    pub name: String,
    pub vendor: String,
    /// The plugin's own id, inside its file.
    pub plugin_id: String,
    pub path: PathBuf,
    pub format: Format,
}

/// Whether `id` names a plugin (rather than a SoundFont or the built-in synth).
pub fn is_plugin_id(id: &str) -> bool {
    id.starts_with(ID_PREFIX) || id.starts_with(crate::vst3::VST3_PREFIX)
}

/// Where CLAP plugins are installed on this platform (and `CLAP_PATH`, if set).
fn folders() -> Vec<PathBuf> {
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let mut dirs = Vec::new();
    #[cfg(target_os = "windows")]
    {
        dirs.extend(env("COMMONPROGRAMFILES").map(|d| d.join("CLAP")));
        dirs.extend(env("LOCALAPPDATA").map(|d| d.join("Programs").join("Common").join("CLAP")));
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push("/Library/Audio/Plug-Ins/CLAP".into());
        dirs.extend(env("HOME").map(|d| d.join("Library/Audio/Plug-Ins/CLAP")));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.extend(env("HOME").map(|d| d.join(".clap")));
        dirs.push("/usr/lib/clap".into());
    }
    if let Some(extra) = std::env::var_os("CLAP_PATH") {
        dirs.extend(std::env::split_paths(&extra));
    }
    dirs
}

/// `.clap` files under `dir`, a few folders deep (vendors put them in their own folder).
fn bundles(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("clap"))
        {
            out.push(path);
        } else if depth > 0 && path.is_dir() {
            bundles(&path, depth - 1, out);
        }
    }
}

/// Every installed instrument plugin, by name: CLAP, then VST3 ones that don't also come as CLAP (CLAP is
/// the better fit, so Surge XT, say, is listed once). Reading plugin files runs their code, so this takes
/// a moment: do it off the UI's critical path, and keep the result.
pub fn scan() -> Vec<PluginInfo> {
    let mut found = scan_clap();
    let vst3: Vec<PluginInfo> = crate::vst3::scan()
        .into_iter()
        .filter(|v| !found.iter().any(|c| c.name.eq_ignore_ascii_case(&v.name)))
        .collect();
    found.extend(vst3);
    found.sort_by_key(|p| p.name.to_lowercase());
    found.dedup_by(|a, b| a.id == b.id);
    found
}

fn scan_clap() -> Vec<PluginInfo> {
    let mut files = Vec::new();
    for dir in folders() {
        bundles(&dir, 3, &mut files);
    }
    let mut found = Vec::new();
    for path in files {
        // SAFETY: loading a plugin runs its code, which is what installing it was for.
        let Ok(entry) = (unsafe { PluginEntry::load(&path) }) else {
            continue;
        };
        let Some(factory) = entry.get_plugin_factory() else {
            continue;
        };
        for descriptor in factory.plugin_descriptors() {
            let text = |s: Option<&std::ffi::CStr>| {
                s.and_then(|s| s.to_str().ok())
                    .unwrap_or_default()
                    .to_owned()
            };
            let plugin_id = text(descriptor.id());
            if plugin_id.is_empty() || !descriptor.features().any(|f| f.to_bytes() == b"instrument")
            {
                continue;
            }
            found.push(PluginInfo {
                id: format!("{ID_PREFIX}{plugin_id}"),
                name: text(descriptor.name()),
                vendor: text(descriptor.vendor()),
                plugin_id,
                path: path.clone(),
                format: Format::Clap,
            });
        }
    }
    found
}
