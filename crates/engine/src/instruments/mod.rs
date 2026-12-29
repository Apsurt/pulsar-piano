mod pulse;
mod soundfont;

pub use pulse::Pulse;
pub use soundfont::SoundFontInstrument;

/// Note-on velocities below this are lifted, so the softest press is quiet rather than silent. Loudness goes
/// with the square of the velocity: a light touch would be some 60 dB down, where rustysynth drops the note.
const SOFT: u8 = 40;
/// What the very softest press plays at.
const SOFTEST: u8 = 25;

/// A note-on velocity (1..=127) that can be heard: `SOFT` and up as they are, softer ones squeezed into
/// `SOFTEST..SOFT`. 0 stays 0: it means note-off.
fn audible(velocity: u8) -> u8 {
    if velocity == 0 || velocity >= SOFT {
        return velocity;
    }
    let along = f32::from(velocity - 1) / f32::from(SOFT - 1);
    SOFTEST + (along * f32::from(SOFT - SOFTEST)).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Instrument, MidiEvent};

    #[test]
    fn soft_velocities_are_lifted_in_order_and_the_rest_kept() {
        assert_eq!(audible(0), 0, "note-off must stay note-off");
        assert_eq!(audible(1), SOFTEST);
        for v in 1..127 {
            assert!(audible(v) <= audible(v + 1));
        }
        for v in SOFT..=127 {
            assert_eq!(audible(v), v);
        }
    }

    #[test]
    fn the_softest_press_sounds() {
        let peak = |velocity| {
            let mut pulse = Pulse::new(44_100);
            pulse.handle(MidiEvent::NoteOn {
                channel: 0,
                key: 60,
                velocity,
            });
            let (mut left, mut right) = ([0.0; 4410], [0.0; 4410]);
            pulse.render(&mut left, &mut right);
            left.iter().fold(0f32, |m, s| m.max(s.abs()))
        };
        let (soft, loud) = (peak(1), peak(127));
        // Under 35 dB apart: quiet, but there.
        assert!(soft < loud && soft > loud / 56.0, "{soft} of {loud}");
    }
}
