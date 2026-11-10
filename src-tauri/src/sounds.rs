//! Track sounds. A song's tracks can each have their own sound; every different one gets a layer in the
//! engine (1–15; layer 0 is the app's sound). Notes Pulsar plays for a track go to its layer, and the UI
//! routes keyboard playing to the layer of the track each key belongs to.

use std::sync::{Arc, Mutex};

use pulsar_engine::{Engine, LAYERS};
use pulsar_plugins::Patch;
use pulsar_song::Sound;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::{Pulsar, plugins};

/// What each layer has on it now (index 0, the app's own, is never used here).
#[derive(Default)]
pub struct Layers(Mutex<Vec<Option<Sound>>>);

#[derive(Serialize)]
pub struct TrackLayers {
    /// Per track, the layer playing it (0: the app's sound).
    layers: Vec<u8>,
    /// The sounds that couldn't be loaded, and why: those tracks play the app's sound.
    failed: Vec<String>,
}

/// Gives each track its sound (`None`: the app's). Sounds already on a layer stay as they are; layers no
/// longer needed are emptied. Blocks (off the main thread) while new ones load.
#[tauri::command]
pub async fn set_track_sounds(
    app: AppHandle,
    sounds: Vec<Option<Sound>>,
) -> Result<TrackLayers, String> {
    let engine = app.state::<Pulsar>().engine()?.clone();
    tauri::async_runtime::spawn_blocking(move || assign(&app, &engine, &sounds))
        .await
        .map_err(|e| e.to_string())?
}

fn assign(
    app: &AppHandle,
    engine: &Arc<Engine>,
    sounds: &[Option<Sound>],
) -> Result<TrackLayers, String> {
    let state = app.state::<Layers>();
    // One change at a time: a second call waits for the first to finish loading.
    let mut layers = state.0.lock().map_err(|e| e.to_string())?;
    layers.resize(LAYERS, None);

    let mut wanted: Vec<&Sound> = Vec::new();
    for sound in sounds.iter().flatten() {
        if !wanted.contains(&sound) {
            wanted.push(sound);
        }
    }
    wanted.truncate(LAYERS - 1);
    for layer in 1..LAYERS {
        if layers[layer].as_ref().is_some_and(|s| !wanted.contains(&s)) {
            layers[layer] = None;
            engine.set_layer(layer, None)?;
        }
    }
    let mut failed = Vec::new();
    for sound in &wanted {
        if layers.iter().any(|l| l.as_ref() == Some(*sound)) {
            continue;
        }
        let Some(layer) = (1..LAYERS).find(|&l| layers[l].is_none()) else {
            break;
        };
        let loaded = if plugins::is_plugin(&sound.instrument) {
            plugins::load_layer(app, engine, layer, sound)
        } else {
            engine.load_layer(layer, &sound.instrument)
        };
        match loaded {
            Ok(()) => layers[layer] = Some((*sound).clone()),
            Err(e) => failed.push(e),
        }
    }
    let layers = sounds
        .iter()
        .map(|sound| {
            sound
                .as_ref()
                .and_then(|s| layers.iter().position(|l| l.as_ref() == Some(s)))
                .map_or(0, |l| l as u8)
        })
        .collect();
    Ok(TrackLayers { layers, failed })
}

/// Where keyboard playing goes: each `(key, layer)` pair's presses to that layer, every other key to `rest`.
#[tauri::command]
pub fn set_route(app: AppHandle, rest: u8, keys: Vec<(u8, u8)>) -> Result<(), String> {
    app.state::<Pulsar>().engine()?.set_route(rest, &keys);
    Ok(())
}

/// The patches of a plugin (Surge XT's, Serum 2's presets) for picking one for a track; none for a plugin
/// whose patches Pulsar can't list.
#[tauri::command]
pub async fn patches(instrument: String) -> Result<Vec<Patch>, String> {
    tauri::async_runtime::spawn_blocking(move || pulsar_plugins::patches(&instrument))
        .await
        .map_err(|e| e.to_string())
}
