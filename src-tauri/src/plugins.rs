//! Instrument plugins (Surge XT and the like) in the app. Plugins have to live on the main thread, so the
//! host sits in a thread-local there; commands and the plugins' own callbacks reach it through
//! `run_on_main_thread`. The engine only ever sees each plugin's audio processor, as an instrument.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};

use pulsar_engine::{Engine, InstrumentInfo};
use pulsar_plugins::{
    GuiRequest, ParentWindow, PluginHost, PluginInfo, SURGE_ID, patch_state, surge_patches,
};
use pulsar_song::Sound;
use tauri::{AppHandle, Emitter, Manager, PhysicalSize, WindowEvent};

use crate::InstrumentState;

/// The label of the window a plugin's editor opens in.
const EDITOR: &str = "plugin-editor";

thread_local! {
    static HOST: RefCell<Option<PluginHost>> = const { RefCell::new(None) };
    /// The plugin playing now: its handle in the host, and what it is.
    static CURRENT: RefCell<Option<(u64, PluginInfo)>> = const { RefCell::new(None) };
}

/// The installed plugins, once scanned. Scanning loads each one, so it happens in the background at start.
#[derive(Default)]
pub struct Installed(pub Mutex<Option<Vec<PluginInfo>>>);

pub fn is_plugin(id: &str) -> bool {
    pulsar_plugins::is_plugin_id(id)
}

pub fn info(plugin: &PluginInfo) -> InstrumentInfo {
    InstrumentInfo {
        id: plugin.id.clone(),
        name: plugin.name.clone(),
        kind: "plugin",
    }
}

/// What's installed so far (nothing until the scan at start has finished).
pub fn installed(app: &AppHandle) -> Vec<PluginInfo> {
    app.state::<Installed>()
        .0
        .lock()
        .ok()
        .and_then(|list| list.clone())
        .unwrap_or_default()
}

/// Sets up the host. Call on the main thread (from `setup`); `state_dir` keeps each plugin's sound.
pub fn init(app: &AppHandle, state_dir: PathBuf) {
    let waker = app.clone();
    let wake = Arc::new(move || {
        let app = waker.clone();
        let _ = waker.run_on_main_thread(move || service(&app));
    });
    match PluginHost::new(wake, Some(state_dir)) {
        Ok(host) => HOST.with(|h| *h.borrow_mut() = Some(host)),
        Err(e) => eprintln!("plugins unavailable: {e}"),
    }
}

/// Finds the installed plugins (slow: run off the main thread), keeps the list and tells the UI.
pub fn scan(app: &AppHandle) {
    let found = pulsar_plugins::scan();
    eprintln!(
        "plugins: {}",
        found
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if let Ok(mut list) = app.state::<Installed>().0.lock() {
        *list = Some(found);
    }
    let _ = app.emit("instruments", ());
}

/// Runs `f` with the host, on the main thread (where this must be called).
fn with_host<T>(f: impl FnOnce(&mut PluginHost) -> Result<T, String>) -> Result<T, String> {
    HOST.with(|h| match h.try_borrow_mut() {
        Ok(mut host) => host
            .as_mut()
            .map_or_else(|| Err("plugins are unavailable".into()), f),
        Err(_) => Err("plugins are busy, try again".into()),
    })
}

/// Runs `f` with the host on the main thread and waits for it. Never call this on the main thread.
fn on_main<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&mut PluginHost) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(with_host(f));
    })
    .map_err(|e| e.to_string())?;
    rx.recv().map_err(|_| "the app is closing".to_string())?
}

/// Starts an installed plugin and plays through it (with the sound it had last time). Not on the main thread.
pub fn load(app: &AppHandle, engine: &Arc<Engine>, id: &str) -> Result<InstrumentInfo, String> {
    let plugin = installed(app)
        .into_iter()
        .find(|p| p.id == id)
        .ok_or("that plugin isn't installed")?;
    let _ = app.emit(
        "instrument",
        InstrumentState {
            state: "loading",
            instrument: info(&plugin),
            error: None,
        },
    );
    let (engine, sample_rate) = (engine.clone(), engine.sample_rate());
    let loading = plugin.clone();
    let result = on_main(app, move |host| {
        let (handle, instrument) = host.load(&loading, sample_rate)?;
        engine.set_instrument(instrument, info(&loading))?;
        CURRENT.with(|c| *c.borrow_mut() = Some((handle, loading)));
        Ok(())
    });
    if let Err(error) = &result {
        let _ = app.emit(
            "instrument",
            InstrumentState {
                state: "failed",
                instrument: info(&plugin),
                error: Some(error.clone()),
            },
        );
    }
    result.map(|()| info(&plugin))
}

/// Starts a copy of an installed plugin on an engine layer, to play a song's track: with one of Surge's
/// patches if `sound` names one, else the plugin's last sound. Not on the main thread.
pub fn load_layer(
    app: &AppHandle,
    engine: &Arc<Engine>,
    layer: usize,
    sound: &Sound,
) -> Result<(), String> {
    let plugin = installed(app)
        .into_iter()
        .find(|p| p.id == sound.instrument)
        .ok_or("that plugin isn't installed")?;
    let state = match &sound.patch {
        Some(id) if plugin.id == SURGE_ID => {
            let patch = surge_patches()
                .into_iter()
                .find(|p| &p.id == id)
                .ok_or_else(|| format!("Surge has no patch {id}"))?;
            Some(patch_state(&patch)?)
        }
        Some(_) => return Err(format!("{} has no patches Pulsar can pick", plugin.name)),
        None => None,
    };
    let (engine, sample_rate) = (engine.clone(), engine.sample_rate());
    on_main(app, move |host| {
        let instrument = host.load_layer(&plugin, sample_rate, state)?;
        engine.set_layer(layer, Some(instrument))
    })
}

/// Another kind of instrument took over: the plugin isn't current any more (its editor closes once the
/// engine lets go of it).
pub fn forget_current(app: &AppHandle) {
    let _ = app.run_on_main_thread(|| CURRENT.with(|c| *c.borrow_mut() = None));
}

/// Does what plugins asked for on the main thread, and what their editors asked of the editor window.
fn service(app: &AppHandle) {
    let requests = HOST.with(|h| match h.try_borrow_mut() {
        Ok(mut host) => host.as_mut().map(PluginHost::service).unwrap_or_default(),
        // Something on the main thread is using the host right now (a plugin's own message loop, say): later.
        Err(_) => {
            let later = app.clone();
            let _ = app.run_on_main_thread(move || service(&later));
            Vec::new()
        }
    });
    for request in requests {
        let Some(window) = app.get_window(EDITOR) else {
            continue;
        };
        match request {
            GuiRequest::Resize { width, height, .. } => {
                let _ = window.set_size(PhysicalSize::new(width, height));
            }
            GuiRequest::Closed { .. } => {
                let _ = window.destroy();
            }
        }
    }
}

/// Opens the current plugin's own editor in its own window (or brings it to the front).
#[tauri::command]
pub fn open_plugin_editor(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_window(EDITOR) {
        let _ = window.unminimize();
        return window.set_focus().map_err(|e| e.to_string());
    }
    let (handle, plugin) = CURRENT
        .with(|c| c.borrow().clone())
        .ok_or("pick a plugin in the Sound panel first")?;
    let window = tauri::window::WindowBuilder::new(&app, EDITOR)
        .title(format!("{} · Pulsar", plugin.name))
        .resizable(false)
        .visible(false)
        .build()
        .map_err(|e| e.to_string())?;
    let parent = parent_window(&window)?;
    // SAFETY: the editor is shut down before its window goes: closing the window closes the editor first
    // (below), and when the host shuts a plugin down it asks for the window to be closed afterwards.
    let size = with_host(|host| unsafe { host.open_editor(handle, parent) });
    let (width, height) = match size {
        Ok(size) => size,
        Err(e) => {
            let _ = window.destroy();
            return Err(e);
        }
    };
    let _ = window.set_size(PhysicalSize::new(width, height));
    let _ = window.show();
    let _ = window.set_focus();
    // VST3 editors ask to be resized by being asked: check now and then while this one is open.
    if with_host(|host| Ok(host.wants_polling())).unwrap_or(false) {
        let poller = app.clone();
        std::thread::spawn(move || {
            while poller.get_window(EDITOR).is_some() {
                std::thread::sleep(std::time::Duration::from_millis(250));
                let app = poller.clone();
                let _ = poller.run_on_main_thread(move || service(&app));
            }
        });
    }
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { .. } = event {
            let _ = with_host(|host| {
                host.close_editor(handle);
                Ok(())
            });
        }
    });
    Ok(())
}

#[cfg(windows)]
fn parent_window(window: &tauri::Window) -> Result<ParentWindow, String> {
    Ok(ParentWindow::Win32(
        window.hwnd().map_err(|e| e.to_string())?.0,
    ))
}

#[cfg(not(windows))]
fn parent_window(_window: &tauri::Window) -> Result<ParentWindow, String> {
    Err("plugin editors only open on Windows for now".into())
}

/// Saves every plugin's sound; for when the app is closing (on the main thread).
pub fn save_all() {
    let _ = with_host(|host| {
        host.save_all();
        Ok(())
    });
}
