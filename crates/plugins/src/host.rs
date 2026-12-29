//! The main-thread side of hosting: plugin instances, their editors, their saved sounds.

use std::collections::HashMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use clack_extensions::gui::{
    GuiApiType, GuiConfiguration, GuiSize, HostGui, HostGuiImpl, PluginGui, Window,
};
use clack_extensions::log::{HostLog, HostLogImpl, LogSeverity};
use clack_extensions::state::{HostState, HostStateImpl, PluginState};
use clack_host::prelude::*;
use pulsar_engine::{Instrument, MAX_BLOCK};

use crate::scan::Format;
use crate::vst3::{self, Vst3Instrument};
use crate::{PluginInfo, PluginInstrument};

/// Asks for [`PluginHost::service`] to be called soon on the main thread. Called from any thread.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The native window a plugin's editor goes inside, made and owned by the app.
#[derive(Clone, Copy, Debug)]
pub enum ParentWindow {
    /// A Windows `HWND`.
    Win32(*mut std::ffi::c_void),
    /// A macOS `NSView`.
    Cocoa(*mut std::ffi::c_void),
    /// An X11 window id.
    X11(std::ffi::c_ulong),
}

/// Something a plugin's editor asked of its window, for whoever owns the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuiRequest {
    Resize {
        handle: u64,
        width: u32,
        height: u32,
    },
    /// The editor went away (the plugin closed it, or the plugin was unloaded): close its window.
    Closed { handle: u64 },
}

/// Host callbacks any thread may make.
pub(crate) struct Shared {
    handle: u64,
    wake: Waker,
    callback: AtomicBool,
    requests: Mutex<Vec<GuiRequest>>,
}

impl Shared {
    fn request(&self, request: GuiRequest) {
        if let Ok(mut requests) = self.requests.lock() {
            requests.push(request);
        }
        (self.wake)();
    }
}

impl<'a> SharedHandler<'a> for Shared {
    // Pulsar keeps plugins processing all the time, so there's nothing to restart or wake up.
    fn request_restart(&self) {}
    fn request_process(&self) {}
    fn request_callback(&self) {
        self.callback.store(true, Ordering::Release);
        (self.wake)();
    }
}

impl HostLogImpl for Shared {
    fn log(&self, severity: LogSeverity, message: &str) {
        eprintln!("plugin [{severity:?}] {message}");
    }
}

impl HostGuiImpl for Shared {
    fn resize_hints_changed(&self) {}
    fn request_resize(&self, size: GuiSize) -> Result<(), HostError> {
        self.request(GuiRequest::Resize {
            handle: self.handle,
            width: size.width,
            height: size.height,
        });
        Ok(())
    }
    fn request_show(&self) -> Result<(), HostError> {
        Ok(())
    }
    fn request_hide(&self) -> Result<(), HostError> {
        Ok(())
    }
    fn closed(&self, _was_destroyed: bool) {
        self.request(GuiRequest::Closed {
            handle: self.handle,
        });
    }
}

/// Host callbacks made on the main thread.
pub(crate) struct MainThread;

impl<'a> MainThreadHandler<'a> for MainThread {}

impl HostStateImpl for MainThread {
    // The sound is saved when its editor closes and when the plugin is unloaded, changed or not.
    fn mark_dirty(&self) {}
}

pub(crate) struct Host;

impl HostHandlers for Host {
    type Shared<'a> = Shared;
    type MainThread<'a> = MainThread;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &Self::Shared<'_>) {
        builder
            .register::<HostLog>()
            .register::<HostGui>()
            .register::<HostState>();
    }
}

/// A loaded plugin's main-thread side, by format.
enum Kind {
    Clap(PluginInstance<Host>),
    /// Shared with its [`Vst3Instrument`] on the audio thread.
    Vst3(vst3::Shared),
}

struct Loaded {
    handle: u64,
    info: PluginInfo,
    kind: Kind,
    /// Set when the engine has let go of this plugin's audio processor.
    retired: Arc<AtomicBool>,
    editor: bool,
    /// Its sound is saved for next time. Copies playing a song's tracks aren't: that sound is the track's.
    remember: bool,
}

/// All loaded plugins. Lives on the main thread (plugins require it), and isn't `Send`.
pub struct PluginHost {
    wake: Waker,
    /// Where each plugin's sound is kept between runs.
    state_dir: Option<PathBuf>,
    info: HostInfo,
    /// CLAP plugin files stay loaded once used, so switching back is quick.
    entries: HashMap<PathBuf, PluginEntry>,
    loaded: Vec<Loaded>,
    next: u64,
}

impl PluginHost {
    pub fn new(wake: Waker, state_dir: Option<PathBuf>) -> Result<Self, String> {
        let info = HostInfo::new(
            "Pulsar",
            "Apsurt",
            "https://github.com/Apsurt/pulsar-piano",
            env!("CARGO_PKG_VERSION"),
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            wake,
            state_dir,
            info,
            entries: HashMap::new(),
            loaded: Vec::new(),
            next: 1,
        })
    }

    /// Starts `plugin` for audio at `sample_rate`, with the sound it had last time. Returns its handle (for
    /// the editor) and the instrument to give the engine.
    pub fn load(
        &mut self,
        plugin: &PluginInfo,
        sample_rate: u32,
    ) -> Result<(u64, Box<dyn Instrument>), String> {
        let saved = self.state_file(plugin).and_then(|f| std::fs::read(f).ok());
        self.start(plugin, sample_rate, saved, true)
    }

    /// Starts another copy of `plugin` to play a song's track: with `state` (its saved sound, a Surge
    /// patch, say) or else the sound it was last left on. Nothing it does is saved.
    pub fn load_layer(
        &mut self,
        plugin: &PluginInfo,
        sample_rate: u32,
        state: Option<Vec<u8>>,
    ) -> Result<Box<dyn Instrument>, String> {
        let state = state.or_else(|| self.state_file(plugin).and_then(|f| std::fs::read(f).ok()));
        Ok(self.start(plugin, sample_rate, state, false)?.1)
    }

    fn start(
        &mut self,
        plugin: &PluginInfo,
        sample_rate: u32,
        saved: Option<Vec<u8>>,
        remember: bool,
    ) -> Result<(u64, Box<dyn Instrument>), String> {
        let handle = self.next;
        self.next += 1;
        let retired = Arc::new(AtomicBool::new(false));
        let on_drop: Box<dyn FnOnce() + Send> = {
            let (retired, wake) = (retired.clone(), self.wake.clone());
            Box::new(move || {
                retired.store(true, Ordering::Release);
                wake();
            })
        };
        let (kind, instrument): (Kind, Box<dyn Instrument>) = match plugin.format {
            Format::Clap => {
                let (instance, processor) =
                    self.load_clap(plugin, handle, sample_rate, saved.as_deref())?;
                (
                    Kind::Clap(instance),
                    Box::new(PluginInstrument::new(processor, on_drop)),
                )
            }
            Format::Vst3 => {
                let shared = vst3::load(&plugin.path, sample_rate, saved.as_deref())
                    .map_err(|e| format!("{}: {e}", plugin.name))?;
                let instrument = Vst3Instrument::new(shared.clone(), sample_rate, on_drop);
                (Kind::Vst3(shared), Box::new(instrument))
            }
        };
        self.loaded.push(Loaded {
            handle,
            info: plugin.clone(),
            kind,
            retired,
            editor: false,
            remember,
        });
        Ok((handle, instrument))
    }

    fn load_clap(
        &mut self,
        plugin: &PluginInfo,
        handle: u64,
        sample_rate: u32,
        saved: Option<&[u8]>,
    ) -> Result<(PluginInstance<Host>, StoppedPluginAudioProcessor<Host>), String> {
        let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", plugin.name);
        if !self.entries.contains_key(&plugin.path) {
            // SAFETY: loading a plugin runs its code, which is what installing it was for.
            let entry = unsafe { PluginEntry::load(&plugin.path) }.map_err(|e| fail(&e))?;
            self.entries.insert(plugin.path.clone(), entry);
        }
        let entry = &self.entries[&plugin.path];
        let id = CString::new(plugin.plugin_id.as_str()).map_err(|e| fail(&e))?;
        let wake = self.wake.clone();
        let mut instance = PluginInstance::<Host>::new(
            move |_| Shared {
                handle,
                wake,
                callback: AtomicBool::new(false),
                requests: Mutex::new(Vec::new()),
            },
            |_| MainThread,
            entry,
            &id,
            &self.info,
        )
        .map_err(|e| fail(&e))?;
        if let Some(saved) = saved {
            let plugin_handle = instance.plugin_handle();
            if let Some(state) = plugin_handle.get_extension::<PluginState>()
                && state.load(&plugin_handle, &mut &saved[..]).is_err()
            {
                eprintln!("{}: couldn't restore its last sound", plugin.name);
            }
        }
        let processor = instance
            .activate(
                |_, _| (),
                PluginAudioConfiguration {
                    sample_rate: f64::from(sample_rate),
                    min_frames_count: 1,
                    max_frames_count: MAX_BLOCK as u32,
                },
            )
            .map_err(|e| fail(&e))?;
        Ok((instance, processor))
    }

    /// Runs on the main thread when a plugin [woke](Waker) it (and every so often while a VST3 editor is
    /// open): does what plugins asked for there, and shuts down (saving their sound first) plugins the engine
    /// has let go of. Returns what editors asked of their windows.
    pub fn service(&mut self) -> Vec<GuiRequest> {
        let mut requests = Vec::new();
        for loaded in &mut self.loaded {
            match &mut loaded.kind {
                Kind::Clap(instance) => {
                    if instance.access_shared_handler(|s| s.callback.swap(false, Ordering::AcqRel))
                    {
                        instance.call_on_main_thread_callback();
                    }
                    instance
                        .access_shared_handler(|s| {
                            s.requests.lock().map(|mut r| std::mem::take(&mut *r))
                        })
                        .map(|r| requests.extend(r))
                        .ok();
                }
                Kind::Vst3(plugin) if loaded.editor => {
                    if let Ok(plugin) = plugin.lock()
                        && let Some((width, height)) = plugin.take_editor_resize_request()
                    {
                        requests.push(GuiRequest::Resize {
                            handle: loaded.handle,
                            width: width.max(1) as u32,
                            height: height.max(1) as u32,
                        });
                    }
                }
                Kind::Vst3(_) => {}
            }
        }
        let mut i = 0;
        while i < self.loaded.len() {
            if !self.loaded[i].retired.load(Ordering::Acquire) {
                i += 1;
                continue;
            }
            let mut loaded = self.loaded.remove(i);
            if loaded.editor {
                Self::destroy_editor(&mut loaded);
                requests.push(GuiRequest::Closed {
                    handle: loaded.handle,
                });
            }
            self.save(&mut loaded);
            match &mut loaded.kind {
                // The audio processor is gone, so this can't fail; dropping the instance destroys the plugin.
                Kind::Clap(instance) => {
                    let _ = instance.try_deactivate();
                }
                Kind::Vst3(plugin) => {
                    if let Ok(mut plugin) = plugin.lock() {
                        let _ = plugin.stop_processing();
                    }
                }
            }
        }
        requests
    }

    /// Whether a VST3 plugin's editor is open: those can only ask to be resized by being asked, so whoever
    /// runs [`service`](Self::service) should call it every so often meanwhile.
    pub fn wants_polling(&self) -> bool {
        self.loaded
            .iter()
            .any(|l| l.editor && matches!(l.kind, Kind::Vst3(_)))
    }

    /// Opens the plugin's own editor inside `parent`, a native window the caller made and owns. Returns the
    /// size (in physical pixels; on a Mac, in points) to make that window.
    ///
    /// # Safety
    /// `parent` must stay valid until [`close_editor`](Self::close_editor), or until a
    /// [`GuiRequest::Closed`] for this handle comes back from [`service`](Self::service).
    pub unsafe fn open_editor(
        &mut self,
        handle: u64,
        parent: ParentWindow,
    ) -> Result<(u32, u32), String> {
        let loaded = self.find(handle)?;
        if loaded.editor {
            return Err("its editor is already open".into());
        }
        let size = match &loaded.kind {
            // SAFETY: the caller vouches for the window.
            Kind::Clap(_) => unsafe { Self::open_clap_editor(loaded, parent)? },
            Kind::Vst3(plugin) => {
                // SAFETY: the caller vouches for the window.
                let window = unsafe { vst3_window(parent)? };
                let mut plugin = plugin.lock().map_err(|e| e.to_string())?;
                if !plugin.has_editor() {
                    return Err("this plugin has no editor".into());
                }
                plugin.open_editor(window).map_err(|e| e.to_string())?;
                let (width, height) = plugin
                    .attached_editor_size()
                    .ok()
                    .flatten()
                    .or_else(|| plugin.get_editor_size().ok())
                    .unwrap_or((900, 600));
                (width.max(1) as u32, height.max(1) as u32)
            }
        };
        loaded.editor = true;
        Ok(size)
    }

    /// # Safety
    /// As [`open_editor`](Self::open_editor).
    unsafe fn open_clap_editor(
        loaded: &mut Loaded,
        parent: ParentWindow,
    ) -> Result<(u32, u32), String> {
        let Kind::Clap(instance) = &mut loaded.kind else {
            return Err("not a CLAP plugin".into());
        };
        // SAFETY: the caller vouches for the window.
        let window = unsafe {
            match parent {
                ParentWindow::Win32(hwnd) => Window::from_win32_hwnd(hwnd),
                ParentWindow::Cocoa(view) => Window::from_generic_ptr(GuiApiType::COCOA, view),
                ParentWindow::X11(id) => Window::from_x11_handle(id),
            }
        };
        let plugin = instance.plugin_handle();
        let gui: PluginGui = plugin.get_extension().ok_or("this plugin has no editor")?;
        let config = GuiConfiguration {
            api_type: window.api_type(),
            is_floating: false,
        };
        if !gui.is_api_supported(&plugin, config) {
            return Err("this plugin's editor can't be shown in a Pulsar window".into());
        }
        gui.create(&plugin, config).map_err(|e| e.to_string())?;
        let size = gui.get_size(&plugin).unwrap_or(GuiSize {
            width: 900,
            height: 600,
        });
        // SAFETY: the caller keeps `window` alive while the editor is open.
        if let Err(e) = unsafe { gui.set_parent(&plugin, window) } {
            gui.destroy(&plugin);
            return Err(e.to_string());
        }
        let _ = gui.show(&plugin);
        Ok((size.width, size.height))
    }

    /// The editor's window was resized (by the user): tells a CLAP editor (VST3 editors follow their window).
    pub fn resize_editor(&mut self, handle: u64, width: u32, height: u32) {
        let Ok(loaded) = self.find(handle) else {
            return;
        };
        if let Kind::Clap(instance) = &mut loaded.kind {
            let plugin = instance.plugin_handle();
            if let Some(gui) = plugin.get_extension::<PluginGui>() {
                let _ = gui.set_size(&plugin, GuiSize { width, height });
            }
        }
    }

    /// Closes the editor (its window is about to go) and saves the sound it was left on.
    pub fn close_editor(&mut self, handle: u64) {
        let Some(index) = self.loaded.iter().position(|l| l.handle == handle) else {
            return;
        };
        let mut loaded = self.loaded.remove(index);
        if loaded.editor {
            Self::destroy_editor(&mut loaded);
        }
        self.save(&mut loaded);
        self.loaded.insert(index, loaded);
    }

    /// Saves every loaded plugin's sound, for when the app is closing.
    pub fn save_all(&mut self) {
        let mut loaded = std::mem::take(&mut self.loaded);
        for l in &mut loaded {
            self.save(l);
        }
        self.loaded = loaded;
    }

    fn find(&mut self, handle: u64) -> Result<&mut Loaded, String> {
        self.loaded
            .iter_mut()
            .find(|l| l.handle == handle)
            .ok_or_else(|| "that plugin isn't loaded any more".into())
    }

    fn destroy_editor(loaded: &mut Loaded) {
        match &mut loaded.kind {
            Kind::Clap(instance) => {
                let plugin = instance.plugin_handle();
                if let Some(gui) = plugin.get_extension::<PluginGui>() {
                    let _ = gui.hide(&plugin);
                    gui.destroy(&plugin);
                }
            }
            Kind::Vst3(plugin) => {
                if let Ok(mut plugin) = plugin.lock() {
                    let _ = plugin.close_editor();
                }
            }
        }
        loaded.editor = false;
    }

    fn state_file(&self, plugin: &PluginInfo) -> Option<PathBuf> {
        let name: String = plugin
            .plugin_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let extension = match plugin.format {
            Format::Clap => "clapstate",
            Format::Vst3 => "vst3state",
        };
        Some(self.state_dir.as_ref()?.join(format!("{name}.{extension}")))
    }

    fn save(&self, loaded: &mut Loaded) {
        if !loaded.remember {
            return;
        }
        let Some(file) = self.state_file(&loaded.info) else {
            return;
        };
        let bytes = match &mut loaded.kind {
            Kind::Clap(instance) => {
                let plugin = instance.plugin_handle();
                let Some(state) = plugin.get_extension::<PluginState>() else {
                    return;
                };
                let mut bytes = Vec::new();
                if state.save(&plugin, &mut bytes).is_err() {
                    return;
                }
                bytes
            }
            Kind::Vst3(plugin) => match plugin.lock().map(|p| p.save_state()) {
                Ok(Ok(bytes)) => bytes,
                _ => return,
            },
        };
        let _ = file.parent().map(std::fs::create_dir_all);
        if let Err(e) = std::fs::write(&file, bytes) {
            eprintln!("{}: couldn't save its sound ({e})", loaded.info.name);
        }
    }
}

/// The parent window as `vst3-host` wants it, on platforms where it can embed an editor.
///
/// # Safety
/// The window must stay valid while the editor is open.
// On Linux the X11 handle is safe to make, so there the block has nothing unsafe in it.
#[allow(unused_unsafe)]
unsafe fn vst3_window(parent: ParentWindow) -> Result<vst3_host::WindowHandle, String> {
    // SAFETY: passed on from the caller.
    unsafe {
        match parent {
            #[cfg(target_os = "windows")]
            ParentWindow::Win32(hwnd) => Ok(vst3_host::WindowHandle::from_hwnd(hwnd)),
            #[cfg(target_os = "macos")]
            ParentWindow::Cocoa(view) => Ok(vst3_host::WindowHandle::from_nsview(view)),
            #[cfg(target_os = "linux")]
            ParentWindow::X11(id) => Ok(vst3_host::WindowHandle::from_x11(id as u32)),
            #[allow(unreachable_patterns)]
            _ => Err("plugin editors aren't supported here".into()),
        }
    }
}
