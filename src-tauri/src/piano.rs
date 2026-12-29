//! A real piano for an install without one: the YDP Grand SoundFont (FreePats, from Zenph Studios' samples,
//! CC BY 3.0), downloaded when asked for. Its text file, with the credits and licence, goes next to it.

use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};

use crate::Pulsar;

const URL: &str =
    "https://freepats.zenvoid.org/Piano/YDP-GrandPiano/YDP-GrandPiano-SF2-20160804.tar.bz2";
const SHA256: &str = "d243dc3e182a60df2a16e92828c1821cf3eb5748b45e2e2bdcfa9cf7af056026";
/// What its files are called in the sounds folder.
const NAME: &str = "YDP Grand";

/// Held while downloading, so it happens once at a time.
#[derive(Default)]
pub struct Download(Mutex<()>);

/// Puts the piano in the sounds folder, and says which instrument it is. Its progress goes out as "piano"
/// events, 0 to 1.
#[tauri::command]
pub async fn download_piano(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Download>();
        let _one = state
            .0
            .try_lock()
            .map_err(|_| "The piano is downloading already")?;
        let sounds = app.state::<Pulsar>().engine()?.status().sounds_dir;
        let archive = tauri::async_runtime::block_on(fetch(URL, |done| {
            let _ = app.emit("piano", done);
        }))
        .map_err(|e| format!("The piano couldn't be downloaded: {e}"))?;
        if format!("{:x}", Sha256::digest(&archive)) != SHA256 {
            return Err("The piano that arrived isn't the right file".into());
        }
        unpack(&archive, Path::new(&sounds))
            .map_err(|e| format!("The piano couldn't be saved: {e}"))?;
        let _ = app.emit("instruments", ());
        Ok(format!("sf2:{NAME}.sf2"))
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn fetch(url: &str, progress: impl Fn(f64)) -> Result<Vec<u8>, String> {
    // The updater does the same: whoever is first picks what does the encryption.
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let error = |e: reqwest::Error| e.without_url().to_string();
    let mut response = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .and_then(|client| client.get(url).build().map(|request| (client, request)))
        .map(|(client, request)| client.execute(request))
        .map_err(error)?
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(error)?;
    let size = response.content_length().unwrap_or(0);
    let mut bytes = Vec::with_capacity(size as usize);
    let mut told = 0;
    while let Some(chunk) = response.chunk().await.map_err(error)? {
        bytes.extend_from_slice(&chunk);
        let percent = (bytes.len() as u64 * 100).checked_div(size).unwrap_or(0);
        if percent > told {
            told = percent;
            progress(percent as f64 / 100.0);
        }
    }
    Ok(bytes)
}

/// Its SoundFont and text file, under their own names only once they're whole.
fn unpack(archive: &[u8], sounds: &Path) -> std::io::Result<()> {
    let mut found = false;
    for entry in tar::Archive::new(bzip2::read::BzDecoder::new(archive)).entries()? {
        let mut entry = entry?;
        let kind = match entry.path()?.extension().and_then(|e| e.to_str()) {
            Some("sf2") => "sf2",
            Some("txt") => "txt",
            _ => continue,
        };
        let part = sounds.join(format!("{NAME}.{kind}.part"));
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, sounds.join(format!("{NAME}.{kind}")))?;
        found |= kind == "sf2";
    }
    if found {
        Ok(())
    } else {
        Err(std::io::Error::other("there's no SoundFont in it"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive(files: &[(&str, &str)]) -> Vec<u8> {
        let out = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::fast());
        let mut tar = tar::Builder::new(out);
        for (name, text) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, name, text.as_bytes()).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn unpacks_the_sound_and_its_credits() {
        let dir = std::env::temp_dir().join(format!("pulsar-piano-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = archive(&[
            ("Y/YDP-2016.txt", "by"),
            ("Y/YDP-2016.sf2", "piano"),
            ("Y/x.exe", "no"),
        ]);
        unpack(&good, &dir).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["YDP Grand.sf2", "YDP Grand.txt"]);
        assert_eq!(
            std::fs::read_to_string(dir.join("YDP Grand.sf2")).unwrap(),
            "piano"
        );
        assert!(unpack(&archive(&[("Y/a.txt", "by")]), &dir).is_err());
        assert!(unpack(&good[..good.len() / 2], &dir).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The real one, from its site: `cargo test -p pulsar -- --ignored`.
    #[test]
    #[ignore = "downloads 37 MB"]
    fn downloads_the_real_piano() {
        let told = std::cell::Cell::new(0.0);
        let bytes = tauri::async_runtime::block_on(fetch(URL, |p| {
            assert!(p > told.get());
            told.set(p);
        }))
        .unwrap();
        assert_eq!(told.get(), 1.0);
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), SHA256);
    }
}
