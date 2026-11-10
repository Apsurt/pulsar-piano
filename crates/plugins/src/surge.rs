//! Surge XT's patches, so a track can pick one. Surge keeps them as `.fxp` files in its factory and
//! third-party folders and in the user's own; the patch inside one is exactly what Surge takes as its saved
//! state, so loading a patch is starting Surge with that state.

use std::path::PathBuf;

use crate::patches::{Patch, collect};

/// Pulsar's id for Surge XT (the CLAP version, which is the one listed).
pub const SURGE_ID: &str = "clap:org.surge-synth-team.surge-xt";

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

/// Every Surge patch installed here, unsorted ([`crate::patches`] sorts them).
pub(crate) fn patches() -> Vec<Patch> {
    let mut out = Vec::new();
    for (collection, root) in folders() {
        collect(collection, "fxp", &root, &root, 4, &mut out);
    }
    out
}

/// An `.fxp` is a 60-byte header (`CcnK`, …, `cjs3` for Surge, …) and then the patch, which starts `sub3`.
pub(crate) fn state_of(fxp: &[u8]) -> Option<Vec<u8>> {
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
