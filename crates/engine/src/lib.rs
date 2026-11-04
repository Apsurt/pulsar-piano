//! Pulsar engine: MIDI in -> instruments -> audio out, entirely off the UI thread.
//!
//! This crate must never depend on Tauri, so it can be run and tested as a plain CLI
//! (`cargo run -p pulsar-engine --example play -- <sounds dir>`).

mod audio;
mod event;
mod instrument;
pub mod instruments;
mod key_filter;
mod library;
mod midi_in;
mod route;
mod touch;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use rtrb::{Producer, RingBuffer};
use serde::Serialize;

pub use audio::MAX_BLOCK;
use audio::{AudioCommand, AudioHandle, AudioStats, Renderer};
pub use event::{CC_MODULATION, CC_SUSTAIN, MidiEvent};
pub use instrument::Instrument;
pub use key_filter::KeyFilter;
pub use library::InstrumentInfo;
use midi_in::InputSettings;
pub use midi_in::MidiDevice;
pub use route::LAYERS;
pub use touch::Touch;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where an event came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A MIDI keyboard's playing port.
    Device,
    /// A controller's control port (e.g. Arturia "DAW" port): transport pads; never played.
    Control,
    /// The app itself: on-screen or computer keys.
    App,
}

/// What the engine reports back, for the UI to visualise.
#[derive(Clone, Debug)]
pub enum EngineEvent {
    Midi(MidiEvent, Source),
    Devices(Vec<MidiDevice>),
    InstrumentLoading(InstrumentInfo),
    InstrumentChanged(InstrumentInfo),
    InstrumentFailed {
        instrument: InstrumentInfo,
        error: String,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    pub output_device: String,
    pub sample_rate: u32,
    pub latency_ms: f32,
    pub volume_db: f32,
    pub devices: Vec<MidiDevice>,
    pub instrument: Option<InstrumentInfo>,
    pub sounds_dir: PathBuf,
    pub touch: Touch,
}

pub struct Engine {
    input: Arc<Mutex<Producer<MidiEvent>>>,
    commands: Mutex<Producer<AudioCommand>>,
    events: mpsc::Sender<EngineEvent>,
    sounds_dir: PathBuf,
    audio: AudioHandle,
    stats: Arc<AudioStats>,
    devices: Arc<Mutex<Vec<MidiDevice>>>,
    current: Mutex<Option<InstrumentInfo>>,
    volume_db: AtomicU32,
    /// Touch, the key filter and the strips, shared with the MIDI callbacks.
    settings: Arc<InputSettings>,
    loading: Mutex<()>,
    _housekeeping: mpsc::Sender<()>,
}

impl Engine {
    /// Opens the default audio output and starts watching for MIDI keyboards.
    /// No instrument is loaded yet: call [`Engine::load_instrument`].
    pub fn start(sounds_dir: PathBuf) -> Result<(Self, mpsc::Receiver<EngineEvent>), String> {
        let (input, input_rx) = RingBuffer::new(1024);
        // Room for every layer to change at once, more than once.
        let (commands, commands_rx) = RingBuffer::new(4 * LAYERS);
        let (garbage, garbage_rx) = RingBuffer::new(4 * LAYERS);
        let stats = Arc::new(AudioStats::default());
        let audio = audio::start(Renderer::new(input_rx, commands_rx, garbage, stats.clone()))?;

        let (events, events_rx) = mpsc::channel();
        let input = Arc::new(Mutex::new(input));
        let devices = Arc::new(Mutex::new(Vec::new()));
        let (housekeeping, housekeeping_stop) = mpsc::channel();
        let settings = Arc::new(InputSettings::default());
        midi_in::spawn_housekeeping(
            input.clone(),
            events.clone(),
            garbage_rx,
            devices.clone(),
            settings.clone(),
            housekeeping_stop,
        );

        let engine = Self {
            input,
            commands: Mutex::new(commands),
            events,
            sounds_dir,
            audio,
            stats,
            devices,
            current: Mutex::new(None),
            volume_db: AtomicU32::new(0f32.to_bits()),
            settings,
            loading: Mutex::new(()),
            _housekeeping: housekeeping,
        };
        Ok((engine, events_rx))
    }

    /// Play an event from a non-hardware source (on-screen or computer keyboard), to the sound its key is
    /// routed to, like the keyboard's own.
    pub fn send(&self, event: MidiEvent) {
        midi_in::dispatch(
            &self.input,
            &self.events,
            event,
            Source::App,
            &self.settings.route,
        );
    }

    /// Play an event on one layer's sound (an empty layer plays it on the app's sound, layer 0).
    pub fn send_to(&self, layer: u8, event: MidiEvent) {
        midi_in::dispatch_to(&self.input, &self.events, event, layer);
    }

    /// Where playing goes: presses of `keys` to their layer, every other key to `rest`. Releases follow
    /// their press; letting go of the pedal reaches every layer.
    pub fn set_route(&self, rest: u8, keys: &[(u8, u8)]) {
        self.settings.route.set(rest, keys);
    }

    /// Loads a SoundFont or built-in instrument (as [`Engine::instruments`] lists them) onto a layer other
    /// than the app's own (1 to [`LAYERS`] - 1). Blocks while it loads.
    pub fn load_layer(&self, layer: usize, id: &str) -> Result<(), String> {
        if !(1..LAYERS).contains(&layer) {
            return Err(format!("no layer {layer}"));
        }
        let instrument = library::load(&self.sounds_dir, id, self.audio.sample_rate)?;
        self.set_layer(layer, Some(instrument))
    }

    /// Puts an instrument made outside the engine (a plugin) on a layer other than the app's own, or empties
    /// the layer.
    pub fn set_layer(
        &self,
        layer: usize,
        instrument: Option<Box<dyn Instrument>>,
    ) -> Result<(), String> {
        if !(1..LAYERS).contains(&layer) {
            return Err(format!("no layer {layer}"));
        }
        self.commands
            .lock()
            .map_err(|e| e.to_string())?
            .push(AudioCommand::SetInstrument(layer, instrument))
            .map_err(|_| "audio thread is not keeping up".to_string())
    }

    pub fn instruments(&self) -> Vec<InstrumentInfo> {
        library::scan(&self.sounds_dir)
    }

    /// Blocks while the instrument loads (a large SoundFont can take seconds), then swaps it in.
    pub fn load_instrument(&self, id: &str) -> Result<InstrumentInfo, String> {
        let info = self
            .instruments()
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| format!("no instrument {id}"))?;
        let _one_at_a_time = self.loading.lock().map_err(|e| e.to_string())?;
        let _ = self
            .events
            .send(EngineEvent::InstrumentLoading(info.clone()));

        let result =
            library::load(&self.sounds_dir, id, self.audio.sample_rate).and_then(|instrument| {
                self.commands
                    .lock()
                    .map_err(|e| e.to_string())?
                    .push(AudioCommand::SetInstrument(0, Some(instrument)))
                    .map_err(|_| "audio thread is not keeping up".to_string())
            });
        match result {
            Ok(()) => {
                *self.current.lock().map_err(|e| e.to_string())? = Some(info.clone());
                let _ = self
                    .events
                    .send(EngineEvent::InstrumentChanged(info.clone()));
                Ok(info)
            }
            Err(error) => {
                let _ = self.events.send(EngineEvent::InstrumentFailed {
                    instrument: info,
                    error: error.clone(),
                });
                Err(error)
            }
        }
    }

    /// Plays through an instrument made outside the engine (a plugin, say), reported as `info`.
    pub fn set_instrument(
        &self,
        instrument: Box<dyn Instrument>,
        info: InstrumentInfo,
    ) -> Result<(), String> {
        self.commands
            .lock()
            .map_err(|e| e.to_string())?
            .push(AudioCommand::SetInstrument(0, Some(instrument)))
            .map_err(|_| "audio thread is not keeping up".to_string())?;
        *self.current.lock().map_err(|e| e.to_string())? = Some(info.clone());
        let _ = self.events.send(EngineEvent::InstrumentChanged(info));
        Ok(())
    }

    pub fn sample_rate(&self) -> u32 {
        self.audio.sample_rate
    }

    /// How keyboard velocity maps to loudness, from the next note on.
    pub fn set_touch(&self, touch: Touch) {
        self.settings.touch.store(touch.to_u8(), Ordering::Relaxed);
    }

    /// Lets only these keyboard keys sound (`None`: all of them). Other presses are still reported.
    /// Releases always pass, and notes the app sends itself are never filtered.
    pub fn set_key_filter(&self, keys: Option<&[u8]>) {
        self.settings.filter.set(keys);
    }

    /// While on, the keyboard's pitch bend and modulation (the MiniLab's touch strips) are only reported,
    /// not played, so the app can use them as controls. Turning it on puts both back at rest.
    pub fn set_strips_as_controls(&self, on: bool) {
        self.settings.strips.store(on, Ordering::Relaxed);
        if on && let Ok(mut queue) = self.input.lock() {
            let route = &self.settings.route;
            route.apply(
                MidiEvent::PitchBend {
                    channel: 0,
                    value: 8192,
                },
                |e| {
                    let _ = queue.push(e);
                },
            );
            route.apply(
                MidiEvent::ControlChange {
                    channel: 0,
                    controller: CC_MODULATION,
                    value: 0,
                },
                |e| {
                    let _ = queue.push(e);
                },
            );
        }
    }

    /// 0 dB is unity; -60 dB or lower is silence.
    pub fn set_volume_db(&self, db: f32) {
        let db = db.clamp(-60.0, 6.0);
        self.volume_db.store(db.to_bits(), Ordering::Relaxed);
        let gain = if db <= -60.0 {
            0.0
        } else {
            10f32.powf(db / 20.0)
        };
        if let Ok(mut commands) = self.commands.lock() {
            let _ = commands.push(AudioCommand::SetGain(gain));
        }
    }

    pub fn status(&self) -> Status {
        Status {
            output_device: self.audio.device.clone(),
            sample_rate: self.audio.sample_rate,
            latency_ms: self.stats.latency_us.load(Ordering::Relaxed) as f32 / 1000.0,
            volume_db: f32::from_bits(self.volume_db.load(Ordering::Relaxed)),
            devices: self.devices.lock().map(|d| d.clone()).unwrap_or_default(),
            instrument: self.current.lock().ok().and_then(|c| c.clone()),
            sounds_dir: self.sounds_dir.clone(),
            touch: Touch::from_u8(self.settings.touch.load(Ordering::Relaxed)),
        }
    }
}
