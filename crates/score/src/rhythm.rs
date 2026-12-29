//! Playing time to written time: which grid each beat is on (halves, quarters, triplets…), and the notes put
//! on it. Rolled chords and grace notes are recognised first, since their timing isn't meant to be read.

use crate::meter::{Bar, QUARTER, Tick, ticks};

/// A note on a staff.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// Indexes into `Song::notes`: more than one when tracks sharing the staff double a key.
    pub ids: Vec<usize>,
    pub key: u8,
    pub finger: Option<u8>,
    /// As played, in beats.
    pub start: f64,
    pub end: f64,
    /// As written.
    pub from: Tick,
    pub to: Tick,
    /// Part of a rolled chord.
    pub rolled: bool,
}

/// A chord (or single note) in small type, squeezed in before the note it leads to.
#[derive(Clone, Debug)]
pub struct Grace {
    /// The written start of the note it leads to.
    pub at: Tick,
    /// In playing order.
    pub notes: Vec<Note>,
}

/// A stretch of a bar that shares one grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub start: Tick,
    pub len: Tick,
    pub step: Tick,
    pub triplet: bool,
}

/// Notes starting closer together than this (in beats) are one chord.
const TOGETHER: f64 = 0.03;

/// Indexes of the notes that start together, in order. `notes` are sorted by start.
fn chords(notes: &[Note]) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        match out.last_mut() {
            Some(c) if n.start - notes[c.start].start <= TOGETHER => c.end = i + 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// A chord whose notes come in one after the other, going up, and end together is a rolled chord: MIDI files
/// spell the roll out in time. Its notes are put back at its start.
fn gather_rolls(notes: &mut [Note]) {
    let chords = chords(notes);
    let mut i = 0;
    while i < chords.len() {
        let first = chords[i].clone();
        let (start, end) = (notes[first.start].start, notes[first.start].end);
        let mut last = i;
        while let Some(next) = chords.get(last + 1) {
            let before = &notes[chords[last].clone()];
            let after = &notes[next.clone()];
            let step = after[0].start - before[0].start;
            let rises = before.iter().map(|n| n.key).max() < after.iter().map(|n| n.key).min();
            let ends = after
                .iter()
                .chain(before)
                .all(|n| (n.end - end).abs() < 0.06);
            if !(step < 0.2 && rises && ends && end - after[0].start >= 0.15) {
                break;
            }
            last += 1;
        }
        if last > i {
            for n in &mut notes[first.start..chords[last].end] {
                n.start = start;
                n.rolled = true;
            }
        }
        i = last + 1;
    }
}

/// Takes out grace notes: a very quick run (at most three, an eighth of a beat in all) up to a much longer
/// note. A dotted rhythm looks the same up close, so what comes before has to rule that out.
fn take_graces(notes: &mut Vec<Note>) -> Vec<(f64, Vec<Note>)> {
    let chords = chords(notes);
    let mut taken = vec![false; notes.len()];
    let mut graces = Vec::new();
    for (i, main) in chords.iter().enumerate() {
        let at = notes[main.start].start;
        let mut first = i;
        while first > 0 && i - first < 3 {
            let before = &notes[chords[first - 1].clone()];
            let until = notes[chords[first].start].start;
            let quick = before
                .iter()
                .all(|n| n.end - n.start <= 0.13 && (n.end - until).abs() < 0.03);
            if !quick || at - before[0].start > 0.135 {
                break;
            }
            first -= 1;
        }
        if first == i {
            continue;
        }
        let start = notes[chords[first].start].start;
        // The quicker it is, the shorter the note it leads to can be.
        let long = if at - start < 0.07 { 0.1 } else { 0.45 };
        if notes[main.clone()].iter().any(|n| n.end - n.start < long) {
            continue;
        }
        if first > 0 {
            let gap = start - notes[chords[first - 1].start].start;
            let dotted = (gap - 0.375).abs() < 0.03;
            if dotted || gap < 0.2 {
                continue;
            }
        }
        let run = chords[first].start..main.start;
        taken[run.clone()].fill(true);
        graces.push((at, notes[run].to_vec()));
    }
    let mut taken = taken.into_iter();
    notes.retain(|_| !taken.next().unwrap());
    graces
}

/// Puts a staff's notes on the page's grid. Returns the grid, and its grace notes.
pub fn quantize(notes: &mut Vec<Note>, bars: &[Bar]) -> (Vec<Region>, Vec<Grace>) {
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
    gather_rolls(notes);
    notes.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.key.cmp(&b.key)));
    let graces = take_graces(notes);

    let grid = grid(notes, bars);
    let region = |t: f64| {
        let at = (t * QUARTER as f64 + 0.5) as Tick;
        let i = grid.partition_point(|r| r.start <= at).saturating_sub(1);
        grid[i]
    };
    let snap = |t: f64, r: Region, step: Tick| {
        let inside = t * QUARTER as f64 - r.start as f64;
        let steps = (inside / step as f64).round().max(0.0) as Tick;
        r.start + (steps * step).min(r.len)
    };
    for n in notes.iter_mut() {
        let r = region(n.start);
        n.from = snap(n.start, r, r.step);
        // Files hold notes a little short of their written value, so they get some of it back.
        let end = n.end + (0.06 * (n.end - n.start)).min(0.0625);
        let e = region(end);
        let fine = match (e.triplet, e.step) {
            (true, step) => step.min(16),
            (false, step) => step.min(12),
        };
        n.to = snap(end, e, fine);
        if n.to <= n.from {
            let r = region((n.from as f64 + 0.01) / QUARTER as f64);
            n.to = n.from
                + if r.triplet {
                    r.step.min(16)
                } else {
                    r.step.min(12)
                };
        }
    }
    notes.sort_by_key(|n| (n.from, n.key));
    // The same key twice at once is one note on the page.
    notes.dedup_by(|b, a| {
        let same = (a.from, a.key) == (b.from, b.key);
        if same {
            a.ids.append(&mut b.ids);
            a.to = a.to.max(b.to);
            a.finger = a.finger.or(b.finger);
        }
        same
    });
    let graces = graces
        .into_iter()
        .map(|(at, notes)| {
            let r = region(at);
            Grace {
                at: snap(at, r, r.step),
                notes,
            }
        })
        .collect();
    (grid, graces)
}

/// How hard a grid is to read, by its step; a finer one has to earn it.
fn effort(step: Tick, triplet: bool) -> f64 {
    match (triplet, step) {
        (false, 24..) => 0.05 * f64::from(step < 48),
        (false, 12..) => 0.12,
        (false, 6..) => 0.35,
        (false, _) => 1.2,
        (true, 32..) => 0.25,
        (true, 16..) => 0.2,
        (true, 8..) => 0.45,
        (true, _) => 1.0,
    }
}

/// Picks each beat's grid: the simplest one its notes sit on.
fn grid(notes: &[Note], bars: &[Bar]) -> Vec<Region> {
    let mut starts: Vec<(f64, u8)> = notes
        .iter()
        .map(|n| (n.start * QUARTER as f64, n.key))
        .collect();
    starts.dedup_by(|b, a| (b.0 - a.0).abs() < 0.01 && a.1 == b.1);
    let inside = |from: Tick, len: Tick| {
        // A hair early still belongs to the beat it leads.
        let early = 0.5;
        let a = starts.partition_point(|s| s.0 < from as f64 - early);
        let b = starts.partition_point(|s| s.0 < (from + len) as f64 - early);
        &starts[a..b]
    };
    let cost = |from: Tick, len: Tick, step: Tick, triplet: bool| {
        let mut cost = effort(step, triplet);
        let mut last: Option<(f64, u8, Tick)> = None;
        for &(t, key) in inside(from, len) {
            let at = ((t - from as f64) / step as f64).round() as Tick * step;
            let error = (t - (from + at) as f64) / QUARTER as f64;
            cost += 150.0 * error * error;
            if let Some((before, other, there)) = last
                && there == at
                && t - before > 3.0
            {
                cost += if other == key { 3.0 } else { 0.5 };
            }
            last = Some((t, key, at));
        }
        cost
    };

    let mut out = Vec::new();
    for bar in bars {
        let unit = bar.unit();
        let mut start = bar.start;
        while start < bar.end() {
            let len = unit.min(bar.end() - start);
            let mut best = Region {
                start,
                len,
                step: len,
                triplet: false,
            };
            let mut least = cost(start, len, len, false);
            let halves = [len / 2, len / 4, len / 8, len / 16].map(|s| (s, false));
            let thirds = [len / 3, len / 6, len / 12].map(|s| (s, true));
            for (step, triplet) in halves.into_iter().chain(thirds) {
                let parts = if triplet { 3 } else { 2 };
                if step < 3
                    || len % step != 0
                    || (len / step) % parts != 0
                    || (triplet && len != unit)
                {
                    continue;
                }
                let c = cost(start, len, step, triplet);
                if c < least - 1e-9 {
                    least = c;
                    best = Region {
                        start,
                        len,
                        step,
                        triplet,
                    };
                }
            }
            out.push(best);
            start += len;
        }
        merge_wide_triplets(&mut out, bar, &inside, &cost);
    }
    out
}

/// Three notes over two beats: one group, instead of two triplets tied in the middle.
fn merge_wide_triplets<'a>(
    out: &mut Vec<Region>,
    bar: &Bar,
    inside: &impl Fn(Tick, Tick) -> &'a [(f64, u8)],
    cost: &impl Fn(Tick, Tick, Tick, bool) -> f64,
) {
    if bar.unit() != QUARTER || bar.len != bar.full() {
        return;
    }
    let wide = 2 * QUARTER;
    let mut i = out.partition_point(|r| r.start < bar.start);
    while i + 1 < out.len() {
        let (a, b) = (out[i], out[i + 1]);
        let paired = a.triplet && b.triplet && a.len == QUARTER && b.len == QUARTER;
        let on_beat = (a.start - bar.start) % wide == 0;
        let has = |at: Tick| {
            inside(a.start, wide)
                .iter()
                .any(|s| (s.0 - (a.start + at) as f64).abs() < 2.5)
        };
        if paired && on_beat && has(32) && has(64) && cost(a.start, wide, 32, true) < 0.4 {
            out[i] = Region {
                start: a.start,
                len: wide,
                step: 32,
                triplet: true,
            };
            out.remove(i + 1);
        }
        i += 1;
    }
}

/// The last written moment of the notes, before they're put on a grid.
pub fn last_tick(notes: &[Note]) -> Tick {
    notes
        .iter()
        .map(|n| ticks(n.end - 0.02).max(ticks(n.start) + 1))
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::bars;

    /// Key, from and to, in ticks.
    type Written = (u8, Tick, Tick);

    /// Notes given as (key, start, length), in 4/4.
    fn written(notes: &[(u8, f64, f64)]) -> (Vec<Written>, Vec<Region>, Vec<Grace>) {
        let song = crate::tests::song(notes);
        let mut notes = crate::staff_notes(&song, |_| true);
        let bars = bars(&song, last_tick(&notes));
        let (grid, graces) = quantize(&mut notes, &bars);
        let notes = notes.iter().map(|n| (n.key, n.from, n.to)).collect();
        (notes, grid, graces)
    }

    #[test]
    fn short_notes_get_their_value_back() {
        let (notes, ..) = written(&[(60, 0.0, 0.9479), (62, 1.0, 0.2354), (64, 1.25, 0.7)]);
        assert_eq!(notes, vec![(60, 0, 48), (62, 48, 60), (64, 60, 96)]);
    }

    #[test]
    fn finds_triplets() {
        let third = 1.0 / 3.0;
        let (notes, grid, _) = written(&[
            (60, 0.0, third),
            (62, third, third),
            (64, 2.0 * third, third),
            (65, 1.0, 0.5),
            (67, 1.5, 0.5),
        ]);
        assert_eq!(notes[1], (62, 16, 32));
        assert_eq!(notes[2], (64, 32, 48));
        assert!(grid[0].triplet && !grid[1].triplet);
        // Over two beats, they're one group.
        let two = 2.0 * third;
        let (_, grid, _) = written(&[
            (60, 0.0, two),
            (62, two, two),
            (64, 2.0 * two, two),
            (65, 2.0, 2.0),
        ]);
        assert_eq!((grid[0].len, grid[0].step, grid[0].triplet), (96, 32, true));
    }

    #[test]
    fn a_rolled_chord_is_one_chord() {
        let (notes, ..) = written(&[(53, 0.0, 3.99), (57, 0.15, 3.84), (60, 0.302, 3.69)]);
        assert_eq!(notes, vec![(53, 0, 192), (57, 0, 192), (60, 0, 192)]);
    }

    #[test]
    fn quick_notes_before_a_long_one_are_graces() {
        let (notes, _, graces) = written(&[(60, 0.0, 0.87), (64, 0.875, 0.117), (65, 1.0, 0.95)]);
        assert_eq!(notes.len(), 2);
        assert_eq!((graces[0].at, graces[0].notes[0].key), (48, 64));
        // Not in a dotted rhythm.
        let (notes, _, graces) = written(&[(60, 0.5, 0.375), (64, 0.875, 0.125), (65, 1.0, 0.95)]);
        assert_eq!((notes.len(), graces.len()), (3, 0));
    }
}
