//! Plugins whose own sounds (patches, presets) Pulsar can list, so a track can pick one: Surge XT's `.fxp`
//! patches and Serum 2's `.SerumPreset` presets. Each comes from files in the plugin's own folders, and
//! loading one is starting the plugin with the saved state Pulsar makes from the file.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{serum, surge};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Patch {
    /// `<collection>/<folders>/<name>`, the same on every computer with the plugin: what a song stores.
    pub id: String,
    pub name: String,
    /// Its folders inside the collection, e.g. "Leads", or "" at the top.
    pub category: String,
    /// "User", "Factory", or another collection the plugin has ("Third party" for Surge).
    pub collection: String,
    #[serde(skip)]
    pub path: PathBuf,
}

/// Every patch of the plugin with this id installed here (none for plugins Pulsar can't list patches of):
/// the user's own first, then factory, then any others; by folder and name within each.
pub fn patches(plugin: &str) -> Vec<Patch> {
    let mut out = if plugin == surge::SURGE_ID {
        surge::patches()
    } else if plugin == serum::SERUM_ID {
        serum::patches()
    } else {
        Vec::new()
    };
    let order = |c: &str| match c {
        "User" => 0,
        "Factory" => 1,
        _ => 2,
    };
    out.sort_by_cached_key(|p| {
        (
            order(&p.collection),
            p.collection.to_lowercase(),
            p.category.to_lowercase(),
            p.name.to_lowercase(),
        )
    });
    out.dedup_by(|a, b| a.id == b.id);
    out
}

/// The saved state that starts the plugin with this id on its patch `id` (a [`Patch::id`]).
pub fn patch_state(plugin: &str, id: &str) -> Result<Vec<u8>, String> {
    let (owner, noun) = if plugin == surge::SURGE_ID {
        ("Surge", "patch")
    } else if plugin == serum::SERUM_ID {
        ("Serum", "preset")
    } else {
        return Err("that plugin has no patches Pulsar can pick".into());
    };
    let patch = patches(plugin)
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("{owner} has no {noun} {id}"))?;
    let bytes = std::fs::read(&patch.path).map_err(|e| format!("{}: {e}", patch.name))?;
    let state = if plugin == surge::SURGE_ID {
        surge::state_of(&bytes)
    } else {
        serum::state_of(&bytes)
    };
    state.ok_or_else(|| format!("{} isn't a {owner} {noun}", patch.name))
}

/// Adds the files with extension `ext` under `dir` (and up to `depth` folders down) to `out`, as patches
/// of `collection`, whose folder is `root`.
pub(crate) fn collect(
    collection: &str,
    ext: &str,
    root: &Path,
    dir: &Path,
    depth: u32,
    out: &mut Vec<Patch>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth > 0 {
                collect(collection, ext, root, &path, depth - 1, out);
            }
            continue;
        }
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            continue;
        }
        let (Some(name), Ok(relative)) = (path.file_stem(), path.strip_prefix(root)) else {
            continue;
        };
        let folders: Vec<String> = relative
            .parent()
            .into_iter()
            .flat_map(|p| p.components())
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let name = name.to_string_lossy().into_owned();
        let mut id = vec![collection.to_owned()];
        id.extend(folders.iter().cloned());
        id.push(name.clone());
        out.push(Patch {
            id: id.join("/"),
            name,
            category: folders.join(" / "),
            collection: collection.to_owned(),
            path,
        });
    }
}
