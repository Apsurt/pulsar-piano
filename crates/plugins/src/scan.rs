//! Finding installed instrument plugins: CLAP (the standard folders, every `.clap` in them, every
//! instrument inside) and VST3 (see [`crate::vst3`]).

use std::collections::HashMap;
use std::env::consts::ARCH;
use std::path::{Path, PathBuf};

use clack_host::prelude::*;
use serde::{Deserialize, Serialize};

/// Pulsar's ids for CLAP plugins are this plus the plugin's own id.
pub const ID_PREFIX: &str = "clap:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    Clap,
    Vst3,
}

/// An instrument plugin installed on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

/// What a plugin file had in it when it was last read.
#[derive(Serialize, Deserialize)]
struct Seen {
    /// When the file last changed, and its size: if they're the same, so are its plugins.
    stamp: (u64, u64),
    plugins: Vec<PluginInfo>,
}

/// The plugin files read before, so they needn't all be loaded at every start.
#[derive(Default, Serialize, Deserialize)]
struct Known {
    /// Whose processor they were read on: a plugin may only come for one.
    arch: String,
    files: HashMap<PathBuf, Seen>,
}

impl Known {
    fn open(path: Option<&Path>) -> Self {
        path.and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|known| known.arch == ARCH)
            .unwrap_or_else(|| Self {
                arch: ARCH.into(),
                files: HashMap::new(),
            })
    }

    /// Only saves time: if it can't be written, the next scan reads everything again.
    fn save(&self, path: Option<&Path>) {
        let (Some(path), Ok(bytes)) = (path, serde_json::to_vec(self)) else {
            return;
        };
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(path, bytes);
    }

    /// The plugins in each file: as remembered if it hasn't changed, else from `read` (`None` if the file
    /// won't load, which isn't remembered: it may next time). Saved as it goes, since reading is slow.
    fn update(
        &mut self,
        files: &[PathBuf],
        saved: Option<&Path>,
        read: impl Fn(&Path) -> Option<Vec<PluginInfo>>,
    ) -> Vec<PluginInfo> {
        let mut found = Vec::new();
        for file in files {
            let stamp = stamp(file);
            if let Some(seen) = self.files.get(file).filter(|seen| seen.stamp == stamp) {
                found.extend(seen.plugins.iter().cloned());
                continue;
            }
            let Some(plugins) = read(file) else {
                eprintln!("{}: couldn't be loaded", file.display());
                continue;
            };
            found.extend(plugins.iter().cloned());
            self.files.insert(file.clone(), Seen { stamp, plugins });
            self.save(saved);
        }
        found
    }
}

/// The latest change to a plugin (a file, or a folder of them) and its size. Its resources don't count:
/// there can be thousands.
fn stamp(path: &Path) -> (u64, u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let changed = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_secs());
    if !meta.is_dir() {
        return (changed, meta.len());
    }
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != "Resources")
        .map(|e| stamp(&e.path()))
        .fold((changed, 0), |(at, size), (t, s)| (at.max(t), size + s))
}

/// Every installed instrument plugin, by name: CLAP, then VST3 ones that don't also come as CLAP (CLAP is
/// the better fit, so Surge XT, say, is listed once). Reading plugin files runs their code, so this takes
/// a moment: do it off the UI's critical path, and one scan at a time. Files that haven't changed since are
/// remembered in `known`.
pub fn scan(known: Option<&Path>) -> Vec<PluginInfo> {
    let mut remembered = Known::open(known);
    let mut clap = Vec::new();
    for dir in folders() {
        bundles(&dir, 3, &mut clap);
    }
    let vst3 = crate::vst3::files();
    let mut found = remembered.update(&clap, known, read_clap);
    let more = remembered.update(&vst3, known, crate::vst3::read);
    let also: Vec<PluginInfo> = more
        .into_iter()
        .filter(|v| !found.iter().any(|c| c.name.eq_ignore_ascii_case(&v.name)))
        .collect();
    found.extend(also);
    found.sort_by_key(|p| p.name.to_lowercase());
    found.dedup_by(|a, b| a.id == b.id);
    found
}

/// The instruments in a `.clap` file, or `None` if it won't load.
fn read_clap(path: &Path) -> Option<Vec<PluginInfo>> {
    // SAFETY: loading a plugin runs its code, which is what installing it was for.
    let entry = unsafe { PluginEntry::load(path) }.ok()?;
    let factory = entry.get_plugin_factory()?;
    let mut found = Vec::new();
    for descriptor in factory.plugin_descriptors() {
        let text = |s: Option<&std::ffi::CStr>| {
            s.and_then(|s| s.to_str().ok())
                .unwrap_or_default()
                .to_owned()
        };
        let plugin_id = text(descriptor.id());
        if plugin_id.is_empty() || !descriptor.features().any(|f| f.to_bytes() == b"instrument") {
            continue;
        }
        found.push(PluginInfo {
            id: format!("{ID_PREFIX}{plugin_id}"),
            name: text(descriptor.name()),
            vendor: text(descriptor.vendor()),
            plugin_id,
            path: path.to_owned(),
            format: Format::Clap,
        });
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn reads_a_plugin_again_only_once_it_changed() {
        let dir = std::env::temp_dir().join(format!("pulsar-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Synth.vst3/Contents/MacOS")).unwrap();
        let (synth, broken) = (dir.join("Synth.vst3"), dir.join("Broken.vst3"));
        std::fs::write(synth.join("Contents/MacOS/Synth"), "one").unwrap();
        std::fs::write(&broken, "").unwrap();
        let saved = dir.join("cache/plugins.json");
        let files = [synth.clone(), broken];

        let read = RefCell::new(Vec::new());
        let scan = || {
            let found = Known::open(Some(&saved)).update(&files, Some(&saved), |path| {
                read.borrow_mut().push(path.to_owned());
                (path == synth).then(|| {
                    vec![PluginInfo {
                        id: "vst3:1".into(),
                        name: "Synth".into(),
                        vendor: String::new(),
                        plugin_id: "1".into(),
                        path: path.to_owned(),
                        format: Format::Vst3,
                    }]
                })
            });
            assert_eq!(found.len(), 1);
            read.take()
        };
        assert_eq!(scan(), files);
        // Unchanged: remembered. One that wouldn't load gets another try.
        assert_eq!(scan(), files[1..]);
        std::fs::write(synth.join("Contents/MacOS/Synth"), "version two").unwrap();
        assert_eq!(scan(), files);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
