//! Sheet music. LilyPond comes with the app as an archive and is unpacked when it's first needed.

use std::sync::{Arc, Mutex};

use pulsar_score::{Engraving, Lilypond, Options};
use tauri::{AppHandle, Manager};

use crate::songs::Songs;

/// LilyPond, once it's unpacked.
#[derive(Default)]
pub struct Drawer(Mutex<Option<Arc<Lilypond>>>);

impl Drawer {
    fn lilypond(&self, app: &AppHandle) -> Result<Arc<Lilypond>, String> {
        // Held while unpacking, so two songs opened quickly don't both do it.
        let mut ready = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(lilypond) = &*ready {
            return Ok(lilypond.clone());
        }
        let paths = app.path();
        let archive = paths
            .resource_dir()
            .map_err(|e| e.to_string())?
            .join("resources")
            .join("lilypond.tar.gz");
        let cache = paths.app_cache_dir().map_err(|e| e.to_string())?;
        let lilypond = Lilypond::unpack(&archive, &cache.join("lilypond"), cache.join("sheets"))?;
        Ok(ready.insert(Arc::new(lilypond)).clone())
    }
}

/// A song's sheet music: these tracks of it, with or without the lyrics and the notes' names.
#[tauri::command]
pub async fn engrave_song(
    app: AppHandle,
    id: String,
    tracks: Vec<usize>,
    lyrics: bool,
    names: bool,
) -> Result<Engraving, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let song = app.state::<Songs>().0.load(&id)?;
        let score = pulsar_score::write(
            &song,
            &Options {
                tracks,
                lyrics,
                names,
            },
        )
        .ok_or("There are no notes to write down")?;
        score.engrave(&*app.state::<Drawer>().lilypond(&app)?)
    })
    .await
    .map_err(|e| e.to_string())?
}
