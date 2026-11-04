//! The audio-thread side: a plugin's audio processor as an engine [`Instrument`].

use clack_host::events::Match;
use clack_host::events::event_types::{MidiEvent as ClapMidi, NoteOffEvent, NoteOnEvent};
use clack_host::prelude::*;
use pulsar_engine::{Instrument, MidiEvent};

use crate::host::Host;

/// Events waiting for the next block. More than this in one block (a few milliseconds) are dropped
/// rather than letting the buffer grow on the audio thread.
const EVENTS: usize = 256;

pub struct PluginInstrument {
    /// `None` only while being dropped.
    processor: Option<PluginAudioProcessor<Host>>,
    events: EventBuffer,
    outputs: AudioPorts,
    /// Samples processed so far, which CLAP calls steady time.
    steady: u64,
    /// Tells the host this plugin can be shut down, once the processor is gone.
    on_drop: Option<Box<dyn FnOnce() + Send>>,
}

impl PluginInstrument {
    pub(crate) fn new(
        processor: StoppedPluginAudioProcessor<Host>,
        on_drop: Box<dyn FnOnce() + Send>,
    ) -> Self {
        Self {
            processor: Some(processor.into()),
            events: EventBuffer::with_capacity(EVENTS),
            outputs: AudioPorts::with_capacity(2, 1),
            steady: 0,
            on_drop: Some(on_drop),
        }
    }
}

impl Instrument for PluginInstrument {
    fn handle(&mut self, event: MidiEvent) {
        if self.events.len() as usize >= EVENTS {
            return;
        }
        let note =
            |channel: u8, key: u8| Pckn::new(0u16, u16::from(channel), u16::from(key), Match::All);
        match event {
            MidiEvent::NoteOn {
                channel,
                key,
                velocity,
            } if velocity > 0 => {
                self.events.push(&NoteOnEvent::new(
                    0,
                    note(channel, key),
                    f64::from(velocity) / 127.0,
                ));
            }
            MidiEvent::NoteOn { channel, key, .. } | MidiEvent::NoteOff { channel, key, .. } => {
                self.events
                    .push(&NoteOffEvent::new(0, note(channel, key), 0.0));
            }
            // Pedal, pitch bend and the rest go as plain MIDI.
            other => self.events.push(&ClapMidi::new(0, 0, other.to_bytes())),
        }
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len();
        left.fill(0.0);
        right.fill(0.0);
        let Some(processor) = self.processor.as_mut() else {
            return;
        };
        let Ok(processor) = processor.ensure_processing_started() else {
            self.events.clear();
            return;
        };
        let mut outputs = self.outputs.with_output_buffers([AudioPortBuffer {
            latency: 0,
            channels: AudioPortBufferType::f32_output_only([left, right].into_iter()),
        }]);
        let _ = processor.process(
            &InputAudioBuffers::empty(),
            &mut outputs,
            &self.events.as_input(),
            &mut OutputEvents::void(),
            Some(self.steady),
            None,
        );
        self.steady += frames as u64;
        self.events.clear();
    }

    fn retire(&mut self) {
        if let Some(processor) = self.processor.as_mut() {
            processor.ensure_processing_stopped();
        }
    }
}

impl Drop for PluginInstrument {
    fn drop(&mut self) {
        // Stop (if the engine never got to retire it), let go of the processor, and only then tell the host.
        if let Some(mut processor) = self.processor.take() {
            processor.ensure_processing_stopped();
        }
        if let Some(on_drop) = self.on_drop.take() {
            on_drop();
        }
    }
}
