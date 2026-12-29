//! Bars, and how a stretch of time inside one is written as notes: which lengths may cross which beats.

use pulsar_song::Song;

/// Time on the page, in 1/48ths of a quarter note: fine enough for 64ths and for triplet 32nds.
pub type Tick = i32;
pub const QUARTER: Tick = 48;

pub fn ticks(beats: f64) -> Tick {
    (beats * QUARTER as f64).round() as Tick
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub start: Tick,
    pub len: Tick,
    pub numerator: u8,
    pub denominator: u8,
    /// The time signature is written here.
    pub signature: bool,
}

impl Bar {
    pub fn end(&self) -> Tick {
        self.start + self.len
    }

    /// How long the time signature says the bar is.
    pub fn full(&self) -> Tick {
        full_length(self.numerator, self.denominator)
    }

    /// The note value the beat is counted in: rhythms are worked out one of these at a time.
    pub fn unit(&self) -> Tick {
        (4 * QUARTER / self.denominator as Tick).min(QUARTER)
    }

    /// 6/8, 9/8, 12/8: beats of three eighths.
    fn compound(&self) -> bool {
        self.denominator >= 8 && self.numerator > 3 && self.numerator.is_multiple_of(3)
    }

    /// The bar as a tree of beats, for splitting notes along them.
    fn beats(&self) -> Beats {
        let unit = 4 * QUARTER / self.denominator as Tick;
        if self.len != self.full() {
            // A pickup or a cut-off bar: whole beats counted back from its end.
            let first = self.len % unit;
            let mut parts = vec![unit; (self.len / unit) as usize];
            if first > 0 {
                parts.insert(0, first);
            }
            return Beats::of(self.start, &parts, false);
        }
        let parts: Vec<Tick> = match (self.numerator, self.denominator) {
            (12, 8..) => vec![6, 6],
            (n, 8..) if self.compound() => vec![3; n as usize / 3],
            (6, _) => vec![3, 3],
            (4, _) => vec![2, 2],
            (5, _) => vec![3, 2],
            (7, 8..) => vec![2, 2, 3],
            (7, _) => vec![4, 3],
            (n, _) => vec![1; n as usize],
        };
        let parts: Vec<Tick> = parts.iter().map(|p| p * unit).collect();
        Beats::of(self.start, &parts, self.compound())
    }

    /// Splits `[from, to)`, inside this bar, into lengths that can each be written as one note (tied together)
    /// or one rest.
    pub fn split(&self, from: Tick, to: Tick, rest: bool) -> Vec<(Tick, Tick)> {
        let mut out = Vec::new();
        self.beats().split(from, to, rest, &mut out);
        out
    }
}

fn full_length(numerator: u8, denominator: u8) -> Tick {
    (numerator as Tick * 4 * QUARTER / denominator as Tick).max(1)
}

/// Every bar of the song, long enough to hold its last note.
pub fn bars(song: &Song, end: Tick) -> Vec<Bar> {
    let mut signatures: Vec<(Tick, u8, u8)> = Vec::new();
    for s in &song.time_signatures {
        let denominator = if s.denominator.is_power_of_two() && s.denominator <= 32 {
            s.denominator
        } else {
            4
        };
        let at = ticks(s.beat);
        signatures.retain(|(t, ..)| *t != at);
        signatures.push((at, s.numerator.max(1), denominator));
    }
    if signatures.is_empty() {
        signatures.push((0, 4, 4));
    }

    let mut bars: Vec<Bar> = Vec::new();
    for (i, &(from, numerator, denominator)) in signatures.iter().enumerate() {
        let next = signatures.get(i + 1).map(|s| s.0);
        let full = full_length(numerator, denominator);
        let same = bars
            .last()
            .is_some_and(|b| (b.numerator, b.denominator) == (numerator, denominator));
        let mut start = from;
        while next.map_or(start < end || bars.is_empty(), |n| start < n) {
            bars.push(Bar {
                start,
                len: next.map_or(full, |n| full.min(n - start)),
                numerator,
                denominator,
                signature: start == from && !same,
            });
            start += full;
        }
    }
    // A short first bar in a signature of its own is how MIDI files write a pickup.
    if let [first, second, ..] = &mut bars[..]
        && second.signature
        && first.len < second.full()
    {
        (first.numerator, first.denominator) = (second.numerator, second.denominator);
        second.signature = false;
    }
    // Nothing plays after the last note, so bars there aren't written.
    while bars.len() > 1 && bars.last().is_some_and(|b| b.start >= end) {
        bars.pop();
    }
    bars
}

/// A stretch of time and the beats it divides into.
struct Beats {
    start: Tick,
    len: Tick,
    /// Where each beat starts, and the end.
    edges: Vec<Tick>,
    compound: bool,
}

impl Beats {
    fn of(start: Tick, parts: &[Tick], compound: bool) -> Self {
        let mut edges = vec![start];
        for p in parts {
            edges.push(edges.last().unwrap() + p);
        }
        Self {
            start,
            len: edges.last().unwrap() - start,
            edges,
            compound,
        }
    }

    /// A beat inside a bar: three parts if it's a dotted value, otherwise two halves.
    fn inside(start: Tick, len: Tick) -> Self {
        if len % 9 == 0 {
            Self::of(start, &[len / 3; 3], false)
        } else if len % 2 == 0 && len > 3 {
            Self::of(start, &[len / 2; 2], false)
        } else {
            Self::of(start, &[len], false)
        }
    }

    fn split(&self, from: Tick, to: Tick, rest: bool, out: &mut Vec<(Tick, Tick)>) {
        if from >= to {
            return;
        }
        let whole = from == self.start && to == self.start + self.len;
        if self.edges.len() == 2 && (whole || self.len <= 3) {
            if duration(to - from).is_none() && self.len > 3 {
                return Self::inside(self.start, self.len).split(from, to, rest, out);
            }
            return out.push((from, to));
        }
        if self.fits(from, to, rest) {
            return out.push((from, to));
        }
        if let Some(beat) = self
            .edges
            .windows(2)
            .find(|e| from >= e[0] && to <= e[1] && (self.edges.len() > 2 || !whole))
        {
            return Self::inside(beat[0], beat[1] - beat[0]).split(from, to, rest, out);
        }
        // Too long for one note here: cut on a beat. Starting on one, keep as much as possible together.
        let on_beat = self.edges.contains(&from);
        let inner = || self.edges.iter().copied().filter(|&e| e > from && e < to);
        let cut = if on_beat && !rest {
            inner().rev().find(|&e| {
                self.fits(from, e, rest) || self.edges.windows(2).any(|w| w == [from, e])
            })
        } else {
            inner().next()
        };
        match cut.or_else(|| inner().next()) {
            Some(cut) => {
                self.split(from, cut, rest, out);
                self.split(cut, to, rest, out);
            }
            None => out.push((from, to)),
        }
    }

    /// Whether one note (or rest) may cover `[from, to)` without hiding where the beats are.
    fn fits(&self, from: Tick, to: Tick, rest: bool) -> bool {
        let len = to - from;
        if duration(len).is_none() {
            return false;
        }
        let end = self.start + self.len;
        if from == self.start && to == end {
            return !rest || len % 9 != 0 || self.len <= 72;
        }
        if rest {
            return false;
        }
        let on = |t: Tick| self.edges.contains(&t);
        let crosses = self.edges.iter().any(|&e| e > from && e < to);
        if !crosses {
            return false;
        }
        if on(from) && on(to) {
            return true;
        }
        if self.compound {
            return false;
        }
        match self.edges.len() {
            // Two halves: from the start, up to the end, or a syncopation right across the middle.
            3 => {
                from == self.start
                    || to == end
                    || (len * 2 == self.len && (from - self.start) * 4 == self.len)
            }
            // Three beats: from the start, or a beat's length starting halfway into one.
            4 if self.len % 9 == 0 => {
                from == self.start
                    || (len * 3 == self.len && (from - self.start) * 6 % self.len == 0)
            }
            _ => false,
        }
    }
}

/// Splits a stretch of a triplet group, in written (not sounding) time counted from the group's start.
pub fn split_triplet(group: Tick, from: Tick, to: Tick, rest: bool) -> Vec<(Tick, Tick)> {
    let mut out = Vec::new();
    Beats::of(0, &[group / 3; 3], false).split(from, to, rest, &mut out);
    out
}

/// The LilyPond duration for a length, if one note can show it.
pub fn duration(len: Tick) -> Option<&'static str> {
    Some(match len {
        288 => "1.",
        192 => "1",
        144 => "2.",
        96 => "2",
        72 => "4.",
        48 => "4",
        36 => "8.",
        24 => "8",
        18 => "16.",
        12 => "16",
        9 => "32.",
        6 => "32",
        3 => "64",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(numerator: u8, denominator: u8) -> Bar {
        Bar {
            start: 0,
            len: full_length(numerator, denominator),
            numerator,
            denominator,
            signature: true,
        }
    }

    fn written(bar: Bar, from: f64, to: f64, rest: bool) -> String {
        let parts = bar.split(ticks(from), ticks(to), rest);
        assert_eq!(parts.first().unwrap().0, ticks(from));
        assert_eq!(parts.last().unwrap().1, ticks(to));
        let names: Vec<_> = parts
            .iter()
            .map(|(a, b)| duration(b - a).unwrap_or("?"))
            .collect();
        names.join(" ")
    }

    #[test]
    fn notes_show_the_beats() {
        let w = |from, to| written(bar(4, 4), from, to, false);
        assert_eq!(w(0.0, 4.0), "1");
        assert_eq!(w(0.0, 3.0), "2.");
        assert_eq!(w(1.0, 3.0), "2");
        assert_eq!(w(0.5, 1.5), "4");
        assert_eq!(w(1.5, 2.5), "8 8");
        assert_eq!(w(0.0, 2.5), "2 8");
        assert_eq!(w(0.0, 3.5), "2 4.");
        assert_eq!(w(1.5, 4.0), "8 2");
        assert_eq!(w(0.25, 1.0), "8.");
        assert_eq!(written(bar(3, 4), 0.0, 3.0, false), "2.");
        assert_eq!(written(bar(3, 4), 1.0, 3.0, false), "2");
        assert_eq!(written(bar(3, 4), 0.0, 2.5, false), "2 8");
        assert_eq!(written(bar(6, 8), 0.0, 3.0, false), "2.");
        assert_eq!(written(bar(6, 8), 1.0, 2.0, false), "8 8");
        assert_eq!(written(bar(3, 8), 0.0, 1.5, false), "4.");
        assert_eq!(written(bar(9, 8), 0.0, 4.5, false), "2. 4.");
        assert_eq!(written(bar(5, 4), 0.0, 5.0, false), "2. 2");
    }

    #[test]
    fn rests_stay_on_the_beat() {
        let r = |from, to| written(bar(4, 4), from, to, true);
        assert_eq!(r(1.0, 4.0), "4 2");
        assert_eq!(r(0.0, 3.0), "2 4");
        assert_eq!(r(1.0, 3.0), "4 4");
        assert_eq!(r(0.5, 1.5), "8 8");
        assert_eq!(written(bar(3, 4), 1.0, 3.0, true), "4 4");
        assert_eq!(written(bar(6, 8), 1.5, 3.0, true), "4.");
    }

    #[test]
    fn a_short_first_bar_is_a_pickup() {
        let mut song = crate::tests::song(&[(60, 0.0, 0.5), (62, 0.5, 1.5), (64, 2.0, 1.5)]);
        song.time_signatures = vec![
            pulsar_song::TimeSignature {
                beat: 0.0,
                numerator: 1,
                denominator: 8,
            },
            pulsar_song::TimeSignature {
                beat: 0.5,
                numerator: 3,
                denominator: 8,
            },
        ];
        let bars = bars(&song, ticks(3.5));
        assert_eq!(bars.len(), 3);
        assert_eq!(
            (bars[0].len, bars[0].numerator, bars[0].signature),
            (24, 3, true)
        );
        assert!(!bars[1].signature);
        assert_eq!(bars[2].start, ticks(2.0));
    }
}
