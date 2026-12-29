//! VST3 instrument plugins (Vital and the like), through `vst3-host`. The same shape as CLAP: the
//! plugin's editor and saved sound stay with the host on the main thread, and the engine plays it as an
//! [`Instrument`]. Here processor and editor are one object behind a lock, so the audio thread only ever
//! *tries* the lock, and plays a block of silence if the editor has it at that moment (opening, say).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use pulsar_engine::{Instrument, MAX_BLOCK, MidiEvent};
use vst3_host::audio::AudioBuffers;
use vst3_host::midi::{MidiChannel, MidiEvent as Vst3Midi};
use vst3_host::{Plugin, Vst3Host};

use crate::scan::{Format, PluginInfo};

/// Pulsar's ids for VST3 plugins are this plus the plugin's own id.
pub const VST3_PREFIX: &str = "vst3:";
/// Events waiting for the lock. More than this pile up only if the editor holds it a long time; the rest
/// are dropped rather than growing a buffer on the audio thread.
const PENDING: usize = 256;

pub(crate) type Shared = Arc<Mutex<Plugin>>;

/// The VST3 files in the standard folders.
pub(crate) fn files() -> Vec<PathBuf> {
    Vst3Host::builder()
        .scan_default_paths()
        .build()
        .map(|host| host.scan_plugin_paths())
        .unwrap_or_default()
}

/// The instrument in a VST3 file, if it's one (it takes MIDI and makes sound). `None` if it won't load.
pub(crate) fn read(path: &Path) -> Option<Vec<PluginInfo>> {
    let p = vst3_host::discovery::get_plugin_info(path).ok()?;
    if !p.category.contains("Instrument") || !p.has_midi_input || p.audio_outputs == 0 {
        return Some(Vec::new());
    }
    Some(vec![PluginInfo {
        id: format!("{VST3_PREFIX}{}", p.uid),
        name: p.name,
        vendor: p.vendor,
        plugin_id: p.uid,
        path: p.path,
        format: Format::Vst3,
    }])
}

/// Loads `path` ready to play at `sample_rate`, with `state` (its last sound) if given.
pub(crate) fn load(path: &Path, sample_rate: u32, state: Option<&[u8]>) -> Result<Shared, String> {
    let mut host = Vst3Host::builder()
        .sample_rate(f64::from(sample_rate))
        .block_size(MAX_BLOCK)
        .build()
        .map_err(|e| e.to_string())?;
    let mut plugin = host.load_plugin(path).map_err(|e| e.to_string())?;
    if let Some(state) = state
        && plugin.load_state(state).is_err()
    {
        eprintln!("{}: couldn't restore its last sound", path.display());
    }
    plugin.start_processing().map_err(|e| e.to_string())?;
    Ok(Arc::new(Mutex::new(plugin)))
}

pub struct Vst3Instrument {
    plugin: Shared,
    sample_rate: f64,
    /// Made once at full size; each block uses the front of it, so nothing is allocated while playing.
    buffers: AudioBuffers,
    pending: Vec<MidiEvent>,
    /// Tells the host this plugin can be shut down.
    on_drop: Option<Box<dyn FnOnce() + Send>>,
}

impl Vst3Instrument {
    pub(crate) fn new(plugin: Shared, sample_rate: u32, on_drop: Box<dyn FnOnce() + Send>) -> Self {
        let sample_rate = f64::from(sample_rate);
        Self {
            plugin,
            sample_rate,
            buffers: AudioBuffers::new(0, 2, MAX_BLOCK, sample_rate),
            pending: Vec::with_capacity(PENDING),
            on_drop: Some(on_drop),
        }
    }
}

fn convert(event: MidiEvent) -> Option<Vst3Midi> {
    let ch = |c: u8| MidiChannel::from_index(c);
    Some(match event {
        MidiEvent::NoteOn {
            channel,
            key,
            velocity,
        } if velocity > 0 => Vst3Midi::NoteOn {
            channel: ch(channel)?,
            note: key,
            velocity,
        },
        MidiEvent::NoteOn { channel, key, .. } | MidiEvent::NoteOff { channel, key, .. } => {
            Vst3Midi::NoteOff {
                channel: ch(channel)?,
                note: key,
                velocity: 0,
            }
        }
        MidiEvent::ControlChange {
            channel,
            controller,
            value,
        } => Vst3Midi::ControlChange {
            channel: ch(channel)?,
            controller,
            value,
        },
        MidiEvent::ProgramChange { channel, program } => Vst3Midi::ProgramChange {
            channel: ch(channel)?,
            program,
        },
        MidiEvent::ChannelPressure { channel, value } => Vst3Midi::ChannelAftertouch {
            channel: ch(channel)?,
            pressure: value,
        },
        MidiEvent::PitchBend { channel, value } => Vst3Midi::PitchBend {
            channel: ch(channel)?,
            value,
        },
    })
}

impl Instrument for Vst3Instrument {
    fn handle(&mut self, event: MidiEvent) {
        if self.pending.len() < PENDING {
            self.pending.push(event);
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(MAX_BLOCK);
        left.fill(0.0);
        right.fill(0.0);
        let Ok(mut plugin) = self.plugin.try_lock() else {
            return;
        };
        for event in self.pending.drain(..) {
            if let Some(event) = convert(event) {
                let _ = plugin.send_midi_event(event);
            }
        }
        // Within the capacity made up front: no allocation.
        for channel in &mut self.buffers.outputs {
            channel.resize(frames, 0.0);
        }
        self.buffers.block_size = frames;
        self.buffers.sample_rate = self.sample_rate;
        if plugin.process_audio(&mut self.buffers).is_ok() {
            let outputs = &self.buffers.outputs;
            left[..frames].copy_from_slice(&outputs[0][..frames]);
            right[..frames].copy_from_slice(&outputs[outputs.len().min(2) - 1][..frames]);
        }
    }

    fn retire(&mut self) {
        if let Ok(mut plugin) = self.plugin.try_lock() {
            let _ = plugin.stop_processing();
        }
    }
}

impl Drop for Vst3Instrument {
    fn drop(&mut self) {
        if let Some(on_drop) = self.on_drop.take() {
            on_drop();
        }
    }
}
