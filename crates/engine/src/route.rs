//! Where keyboard playing goes. The engine has an instrument per MIDI channel: 0 is the app's sound, the
//! others are a song's track sounds. The app picks a channel for each key (the track that key belongs to
//! right now) and one for the rest; a key's release always follows its press, wherever the route has moved
//! since. Lock-free, because the MIDI callback reads it on every event.

use std::sync::atomic::{AtomicU8, AtomicU16, Ordering};

use crate::{CC_SUSTAIN, MidiEvent};

/// Instruments the engine can hold at once: one per MIDI channel.
pub const LAYERS: usize = 16;

pub(crate) struct Route {
    /// Per key: the channel a press goes to.
    keys: [AtomicU8; 128],
    /// Per key: the channel its last press went to, for the release.
    held: [AtomicU8; 128],
    /// One bit per channel playing is routed to: the pedal, bend and the like go to all of them.
    channels: AtomicU16,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            keys: std::array::from_fn(|_| AtomicU8::new(0)),
            held: std::array::from_fn(|_| AtomicU8::new(0)),
            channels: AtomicU16::new(1),
        }
    }
}

impl Route {
    /// Presses of `keys` go to their channel, everything else to `rest`.
    pub fn set(&self, rest: u8, keys: &[(u8, u8)]) {
        let rest = rest & 0x0F;
        let mut channels = 1u16 << rest;
        for key in &self.keys {
            key.store(rest, Ordering::Relaxed);
        }
        for &(key, channel) in keys {
            if let Some(slot) = self.keys.get(usize::from(key)) {
                slot.store(channel & 0x0F, Ordering::Relaxed);
                channels |= 1 << (channel & 0x0F);
            }
        }
        self.channels.store(channels, Ordering::Relaxed);
    }

    /// Hands `event` to `push` once for every channel it goes to.
    pub fn apply(&self, event: MidiEvent, mut push: impl FnMut(MidiEvent)) {
        match event {
            MidiEvent::NoteOn { key, .. } if key < 128 => {
                let channel = self.keys[usize::from(key)].load(Ordering::Relaxed);
                self.held[usize::from(key)].store(channel, Ordering::Relaxed);
                push(event.with_channel(channel));
            }
            MidiEvent::NoteOff { key, .. } if key < 128 => {
                push(event.with_channel(self.held[usize::from(key)].load(Ordering::Relaxed)));
            }
            // Letting go of the pedal reaches every sound, so none stays held if the route moved meanwhile.
            MidiEvent::ControlChange {
                controller: CC_SUSTAIN,
                value,
                ..
            } if value < 64 => (0..LAYERS as u8).for_each(|c| push(event.with_channel(c))),
            _ => {
                let channels = self.channels.load(Ordering::Relaxed);
                for channel in 0..LAYERS as u8 {
                    if channels & (1 << channel) != 0 {
                        push(event.with_channel(channel));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn routed(route: &Route, event: MidiEvent) -> Vec<u8> {
        let mut out = Vec::new();
        route.apply(event, |e| out.push(e.channel()));
        out
    }

    const fn on(key: u8) -> MidiEvent {
        MidiEvent::NoteOn {
            channel: 0,
            key,
            velocity: 90,
        }
    }

    const fn off(key: u8) -> MidiEvent {
        MidiEvent::NoteOff {
            channel: 0,
            key,
            velocity: 0,
        }
    }

    #[test]
    fn keys_go_to_their_channel_and_releases_follow_presses() {
        let route = Route::default();
        assert_eq!(routed(&route, on(60)), [0]);
        route.set(2, &[(48, 3)]);
        assert_eq!(routed(&route, on(48)), [3]);
        assert_eq!(routed(&route, on(72)), [2]);
        // The route moves while 48 is held: its release still goes where its press went.
        route.set(5, &[]);
        assert_eq!(routed(&route, off(48)), [3]);
        assert_eq!(routed(&route, off(60)), [0]);
    }

    #[test]
    fn the_pedal_reaches_every_routed_sound_and_letting_go_reaches_all() {
        let route = Route::default();
        route.set(1, &[(40, 4)]);
        let pedal = |value| MidiEvent::ControlChange {
            channel: 0,
            controller: CC_SUSTAIN,
            value,
        };
        assert_eq!(routed(&route, pedal(127)), [1, 4]);
        assert_eq!(routed(&route, pedal(0)).len(), LAYERS);
    }
}
