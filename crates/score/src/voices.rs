//! One line of music or two: a staff's notes, sorted into chords that don't overlap. A held bass note under a
//! moving line needs a second voice; most bars don't.

use crate::meter::{Bar, QUARTER, Tick};
use crate::rhythm::Note;

/// A chord (or a single note) in one voice.
#[derive(Clone, Debug)]
pub struct Event {
    pub from: Tick,
    pub to: Tick,
    /// Low to high.
    pub notes: Vec<Note>,
}

impl Event {
    pub fn rolled(&self) -> bool {
        self.notes.len() > 1 && self.notes.iter().any(|n| n.rolled)
    }
}

/// What's still sounding in a voice: until when, and its lowest and highest key.
#[derive(Clone, Copy, PartialEq)]
struct Held {
    from: Tick,
    to: Tick,
    low: u8,
    high: u8,
}

struct Path {
    cost: f64,
    held: [Option<Held>; 2],
    /// Where in `steps` this path's last choice is.
    step: usize,
}

/// A gap up to this long after a note is how it was played, not a rest to read.
const BREATH: Tick = QUARTER / 3;
/// Paths kept after each chord.
const PATHS: usize = 48;

/// Sorts notes (by written start, then key) into an upper and a lower voice. With no need for two, everything
/// is in the first.
pub fn separate(notes: &[Note], bars: &[Bar]) -> [Vec<Event>; 2] {
    let chords: Vec<&[Note]> = notes.chunk_by(|a, b| a.from == b.from).collect();
    // Each step: the one before it, and how many of the chord's notes (from the bottom) go to the lower voice.
    let mut steps: Vec<(usize, usize)> = vec![(0, 0)];
    let mut paths = vec![Path {
        cost: 0.0,
        held: [None, None],
        step: 0,
    }];
    for chord in &chords {
        let now = chord[0].from;
        let mut next: Vec<Path> = Vec::new();
        for path in &paths {
            let held = path.held.map(|h| h.filter(|h| h.to > now));
            for below in 0..=chord.len() {
                let (low, high) = chord.split_at(below);
                let mut cost = path.cost + if below > 0 { 0.3 } else { 0.0 };
                let mut after = held;
                for (voice, group) in [(0, high), (1, low)] {
                    let Some((to, uneven)) = common_end(group) else {
                        continue;
                    };
                    cost += uneven;
                    if let Some(h) = held[voice] {
                        cost += cut_short(h, now);
                    }
                    after[voice] = Some(Held {
                        from: now,
                        to,
                        low: group[0].key,
                        high: group[group.len() - 1].key,
                    });
                }
                if let [Some(upper), Some(lower)] = after
                    && upper.low <= lower.high
                {
                    cost += 1.0;
                }
                match next.iter_mut().find(|p| p.held == after) {
                    Some(same) if same.cost <= cost => {}
                    Some(same) => {
                        same.cost = cost;
                        steps[same.step] = (path.step, below);
                    }
                    None => {
                        steps.push((path.step, below));
                        next.push(Path {
                            cost,
                            held: after,
                            step: steps.len() - 1,
                        });
                    }
                }
            }
        }
        next.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        next.truncate(PATHS);
        paths = next;
    }

    let mut voices = [Vec::new(), Vec::new()];
    let mut step = paths[0].step;
    for chord in chords.iter().rev() {
        let (before, below) = steps[step];
        let (low, high) = chord.split_at(below);
        for (voice, group) in [(0, high), (1, low)] {
            if let Some((to, _)) = common_end(group) {
                voices[voice].push(Event {
                    from: group[0].from,
                    to,
                    notes: group.to_vec(),
                });
            }
        }
        step = before;
    }
    for voice in &mut voices {
        voice.reverse();
        tidy(voice, bars);
    }
    voices
}

/// One end for a chord whose notes may end apart, and what evening them out costs.
fn common_end(group: &[Note]) -> Option<(Tick, f64)> {
    let cost = |to: Tick| {
        group
            .iter()
            .map(|n| f64::from((n.to - to).abs()) / f64::from(QUARTER))
            .sum::<f64>()
    };
    group
        .iter()
        .map(|n| (n.to, cost(n.to)))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
}

/// What it costs to end a held chord at `now`: little for a slight overlap, which is only smooth playing.
fn cut_short(held: Held, now: Tick) -> f64 {
    let lost = held.to - now;
    if lost <= QUARTER / 4 && lost * 2 <= held.to - held.from {
        0.1
    } else {
        0.5 + f64::from(lost) / f64::from(QUARTER)
    }
}

/// Ends each chord by the next one, and lets it last up to it (or to the bar line) over a short gap.
fn tidy(voice: &mut [Event], bars: &[Bar]) {
    for i in 0..voice.len() {
        let before = i.checked_sub(1).map_or(-1, |b| voice[b].to);
        let next = voice.get(i + 1).map_or(Tick::MAX, |e| e.from);
        let event = &mut voice[i];
        event.to = event.to.min(next);
        let line = bars
            .get(bars.partition_point(|b| b.end() < event.to))
            .map_or(event.to, Bar::end);
        let until = next.min(line);
        if until - event.to <= BREATH && event.to - event.from >= QUARTER / 6 {
            event.to = until;
        }
        // A sixteenth by itself, with rests around it, is a short eighth.
        let eighth = QUARTER / 2;
        let alone = before < event.from && event.from + eighth <= until;
        if alone && event.to - event.from == eighth / 2 && event.from % eighth == 0 {
            event.to = event.from + eighth;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::bars;
    use crate::rhythm::{last_tick, quantize};

    fn voices(notes: &[(u8, f64, f64)]) -> [Vec<(u8, Tick, Tick)>; 2] {
        let song = crate::tests::song(notes);
        let mut notes = crate::staff_notes(&song, |_| true);
        let bars = bars(&song, last_tick(&notes));
        quantize(&mut notes, &bars);
        separate(&notes, &bars).map(|v| v.iter().map(|e| (e.notes[0].key, e.from, e.to)).collect())
    }

    #[test]
    fn a_line_is_one_voice() {
        let [one, two] = voices(&[
            (60, 0.0, 1.1),
            (62, 1.0, 0.5),
            (64, 2.0, 0.8),
            (65, 3.0, 1.0),
        ]);
        // A slight overlap is cut, a half-length note keeps its rest, a short gap is filled.
        assert_eq!(
            one,
            vec![(60, 0, 48), (62, 48, 72), (64, 96, 144), (65, 144, 192)]
        );
        assert!(two.is_empty());
    }

    #[test]
    fn a_held_bass_gets_its_own_voice() {
        let [one, two] = voices(&[(43, 0.0, 3.0), (59, 1.0, 2.0), (62, 1.0, 2.0)]);
        assert_eq!(one, vec![(59, 48, 144)]);
        assert_eq!(two, vec![(43, 0, 144)]);
    }
}
