//! Surge XT's patches, so a track can pick one. Surge keeps them as `.fxp` files in its factory and
//! third-party folders and in the user's own; the patch inside one is exactly what Surge takes as its saved
//! state, so loading a patch is starting Surge with that state.

use std::path::{Path, PathBuf};

use serde::Serialize;

/// Pulsar's id for Surge XT (the CLAP version, which is the one listed).
pub const SURGE_ID: &str = "clap:org.surge-synth-team.surge-xt";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SurgePatch {
    /// `<collection>/<folders>/<name>`, the same on every computer with Surge: what a song stores.
    pub id: String,
    pub name: String,
    /// Its folders inside the collection, e.g. "Leads", or "" at the top.
    pub category: String,
    /// "Factory", "Third party" or "User".
    pub collection: &'static str,
    #[serde(skip)]
    pub path: PathBuf,
}

/// The folders Surge reads patches from on this platform, with the collection each one is.
fn folders() -> Vec<(&'static str, PathBuf)> {
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let mut data: Vec<PathBuf> = Vec::new();
    let mut documents: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "windows")]
    {
        data.extend(env("PROGRAMDATA").map(|d| d.join("Surge XT")));
        if let Some(home) = env("USERPROFILE") {
            documents.push(home.join("Documents"));
            documents.push(home.join("OneDrive").join("Documents"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        data.push("/Library/Application Support/Surge XT".into());
        data.extend(env("HOME").map(|h| h.join("Library/Application Support/Surge XT")));
        documents.extend(env("HOME").map(|h| h.join("Documents")));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        data.push("/usr/share/surge-xt".into());
        data.extend(env("HOME").map(|h| h.join(".local/share/surge-xt")));
        documents.extend(env("HOME").map(|h| h.join("Documents")));
    }
    let mut out = Vec::new();
    for dir in data {
        out.push(("Factory", dir.join("patches_factory")));
        out.push(("Third party", dir.join("patches_3rdparty")));
    }
    for dir in documents {
        out.push(("User", dir.join("Surge XT").join("Patches")));
    }
    out
}

/// Every Surge patch installed here: the user's own first, then factory, then third party; by folder and
/// name within each.
pub fn surge_patches() -> Vec<SurgePatch> {
    let mut out = Vec::new();
    for (collection, root) in folders() {
        collect(collection, &root, &root, 4, &mut out);
    }
    let order = |c: &str| {
        ["User", "Factory", "Third party"]
            .iter()
            .position(|x| *x == c)
    };
    out.sort_by_cached_key(|p| {
        (
            order(p.collection),
            p.category.to_lowercase(),
            p.name.to_lowercase(),
        )
    });
    out.dedup_by(|a, b| a.id == b.id);
    out
}

fn collect(
    collection: &'static str,
    root: &Path,
    dir: &Path,
    depth: u32,
    out: &mut Vec<SurgePatch>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            if depth > 0 {
                collect(collection, root, &path, depth - 1, out);
            }
            continue;
        }
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("fxp"))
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
        out.push(SurgePatch {
            id: id.join("/"),
            name,
            category: folders.join(" / "),
            collection,
            path,
        });
    }
}

/// The patch in a Surge `.fxp` file, as Surge's saved state.
pub fn patch_state(patch: &SurgePatch) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(&patch.path).map_err(|e| format!("{}: {e}", patch.name))?;
    state_of(&bytes).ok_or_else(|| format!("{} isn't a Surge patch", patch.name))
}

/// An `.fxp` is a 60-byte header (`CcnK`, …, `cjs3` for Surge, …) and then the patch, which starts `sub3`.
fn state_of(fxp: &[u8]) -> Option<Vec<u8>> {
    let surge = fxp.len() > 92
        && &fxp[0..4] == b"CcnK"
        && &fxp[16..20] == b"cjs3"
        && &fxp[60..64] == b"sub3";
    surge.then(|| fxp[60..].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fxp(id: &[u8; 4], chunk: &[u8]) -> Vec<u8> {
        let mut out = b"CcnK\0\0\0\0FPCh\0\0\0\x01".to_vec();
        out.extend_from_slice(id);
        out.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1]);
        out.extend_from_slice(&[0u8; 28]);
        out.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk);
        out
    }

    #[test]
    fn takes_the_patch_out_of_a_surge_fxp() {
        let chunk = [b"sub3".as_slice(), &[0u8; 28], b"<?xml?><patch/>"].concat();
        assert_eq!(state_of(&fxp(b"cjs3", &chunk)), Some(chunk.clone()));
        assert_eq!(
            state_of(&fxp(b"XfsX", &chunk)),
            None,
            "another synth's preset"
        );
        assert_eq!(state_of(&chunk), None, "no header");
    }
}
