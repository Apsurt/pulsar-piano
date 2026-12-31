//! Key signatures and note names. MIDI only knows keys on the piano; F♯ or G♭ is worked out from the music.
//!
//! Names are places on the line of fifths: … B♭ = -2, F = -1, C = 0, G = 1, … B = 5, F♯ = 6 …

use pulsar_song::Song;

use crate::meter::{Bar, QUARTER};

/// Most sharps or flats a key signature is given.
const MOST: i32 = 6;
/// Beats of wrong notes a new key signature has to save before it's worth writing.
const CHANGE: f64 = 30.0;

fn pitch_class(fifths: i32) -> i32 {
    (fifths * 7).rem_euclid(12)
}

fn in_scale(pitch_class: i32, signature: i32) -> bool {
    (signature - 1..=signature + 5).any(|f| self::pitch_class(f) == pitch_class)
}

/// The key signature of each bar, as sharps (positive) or flats (negative).
pub fn signatures(song: &Song, bars: &[Bar]) -> Vec<i32> {
    // How long each of the 12 notes sounds in each bar, in beats; very long ones count as two.
    let mut heard = vec![[0.0f64; 12]; bars.len()];
    for n in &song.notes {
        let at = (n.start * f64::from(QUARTER) + 0.5) as i32;
        let bar = bars.partition_point(|b| b.start <= at).saturating_sub(1);
        heard[bar][n.key as usize % 12] += n.length.min(2.0);
    }
    let all = (-MOST..=MOST).collect::<Vec<_>>();
    let cost = |bar: &[f64; 12], signature: i32| {
        let total: f64 = bar.iter().sum();
        let sum = |pcs: &[i32]| {
            pcs.iter()
                .map(|&p| bar[p.rem_euclid(12) as usize])
                .sum::<f64>()
        };
        let outside: f64 = (0..12)
            .filter(|&p| !in_scale(p, signature))
            .map(|p| bar[p as usize])
            .sum();
        // Between scales that both fit, the one whose home chord (major or minor) is heard most.
        let major = pitch_class(signature);
        let minor = pitch_class(signature + 3);
        let home = sum(&[major, major + 4, major + 7]).max(sum(&[minor, minor + 3, minor + 7]));
        outside + 0.12 * (total - home) + 0.002 * f64::from(signature.abs()) * total
    };

    let mut costs = vec![0.0f64; all.len()];
    let mut from: Vec<Vec<usize>> = Vec::new();
    for bar in &heard {
        let best = (0..all.len())
            .min_by(|&a, &b| costs[a].total_cmp(&costs[b]))
            .unwrap();
        let change = if from.is_empty() {
            0.0
        } else {
            costs[best] + CHANGE
        };
        let mut came = Vec::new();
        let mut next = Vec::new();
        for (i, &signature) in all.iter().enumerate() {
            let stay = from.is_empty() || costs[i] <= change;
            came.push(if stay { i } else { best });
            next.push(if stay { costs[i] } else { change } + cost(bar, signature));
        }
        costs = next;
        from.push(came);
    }
    let mut at = (0..all.len())
        .min_by(|&a, &b| costs[a].total_cmp(&costs[b]))
        .unwrap();
    let mut out = vec![0; bars.len()];
    for (bar, came) in from.iter().enumerate().rev() {
        out[bar] = all[at];
        at = came[at];
    }
    out
}

/// A name for every note of the song, on the line of fifths.
pub fn spell(song: &Song, bars: &[Bar], signatures: &[i32]) -> Vec<i32> {
    let notes = &song.notes;
    let signature_at = |beat: f64| {
        let at = (beat * f64::from(QUARTER) + 0.5) as i32;
        signatures[bars.partition_point(|b| b.start <= at).saturating_sub(1)]
    };
    let natural = |key: u8, signature: i32| {
        (signature - 1..=signature + 5).find(|&f| pitch_class(f) == i32::from(key) % 12)
    };
    notes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let signature = signature_at(n.start);
            if let Some(name) = natural(n.key, signature) {
                return name;
            }
            // Outside the key: the sharp or the flat, whichever is nearer to the notes around it…
            let near = |other: &&pulsar_song::Note| (other.start - n.start).abs() <= 1.01;
            let around: Vec<f64> = notes[..i]
                .iter()
                .rev()
                .take_while(near)
                .chain(notes[i..].iter().take_while(near))
                .filter_map(|other| natural(other.key, signature))
                .map(f64::from)
                .collect();
            let home = f64::from(signature) + 2.0;
            let center = match around.len() {
                0 => home,
                count => (home + around.iter().sum::<f64>() / count as f64) / 2.0,
            };
            // …and by where it goes: a sharp leads up to the next note, a flat leads down.
            let line = |other: &&pulsar_song::Note| {
                other.track == n.track && (i32::from(other.key) - i32::from(n.key)).abs() == 1
            };
            let next = resolution(notes, i);
            let before = notes[..i]
                .iter()
                .rev()
                .skip_while(|o| o.start >= n.start - 0.03)
                .take_while(|o| o.start >= n.start - 1.1)
                .find(line)
                .filter(|o| o.key > n.key);
            let leads = |other: Option<&pulsar_song::Note>, name: i32| {
                other
                    .and_then(|o| Some((natural(o.key, signature)?, o.key > n.key)))
                    .is_some_and(|(target, up)| name == if up { target + 5 } else { target - 5 })
            };
            let first = (i32::from(n.key) * 7).rem_euclid(12);
            [first - 12, first, first + 12]
                .into_iter()
                .min_by(|&a, &b| {
                    let far = |name: i32| {
                        (f64::from(name) - center).abs()
                            - if leads(next, name) { 4.0 } else { 0.0 }
                            - if leads(before, name) { 2.0 } else { 0.0 }
                    };
                    far(a).total_cmp(&far(b))
                })
                .unwrap()
        })
        .collect()
}

/// The next note of the track, if it's a semitone away. A repeated note goes where its last one goes.
fn resolution(notes: &[pulsar_song::Note], mut i: usize) -> Option<&pulsar_song::Note> {
    for _ in 0..24 {
        let n = &notes[i];
        let after = i
            + 1
            + notes[i + 1..]
                .iter()
                .take_while(|o| o.start <= n.start + 0.03)
                .count();
        let mut soon = (after..notes.len())
            .take_while(|&o| notes[o].start <= n.start + n.length + 0.3)
            .filter(|&o| notes[o].track == n.track);
        if let Some(o) = soon.clone().find(|&o| notes[o].key.abs_diff(n.key) == 1) {
            return Some(&notes[o]);
        }
        i = soon.find(|&o| notes[o].key == n.key)?;
    }
    None
}

/// A note's name as it's said: C♯, B♭. (Without its octave: the staff shows that.)
pub fn label(name: i32) -> String {
    let letter = ["F", "C", "G", "D", "A", "E", "B"][(name + 1).rem_euclid(7) as usize];
    let sharps = (name + 1).div_euclid(7);
    let accidental = if sharps < 0 { "♭" } else { "♯" }.repeat(sharps.unsigned_abs() as usize);
    format!("{letter}{accidental}")
}

/// A note in LilyPond's (Dutch) names: `cis'` is C♯4, `bes,` is B♭2.
pub fn pitch(key: u8, name: i32) -> String {
    let letter = ["f", "c", "g", "d", "a", "e", "b"][(name + 1).rem_euclid(7) as usize];
    let sharps = (name + 1).div_euclid(7);
    let accidental = if sharps < 0 { "es" } else { "is" }.repeat(sharps.unsigned_abs() as usize);
    let octave = (i32::from(key) - sharps).div_euclid(12) - 4;
    let marks = if octave < 0 { "," } else { "'" }.repeat(octave.unsigned_abs() as usize);
    format!("{letter}{accidental}{marks}")
}

/// `\key` for a signature. Major by name; on the page only the sharps or flats show.
pub fn key_command(signature: i32) -> String {
    format!(
        "\\key {} \\major",
        pitch(48, signature).trim_matches([',', '\''])
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meter::bars;

    #[test]
    fn says_names() {
        let said: Vec<String> = [0, 6, 7, -2, -9, 13].map(label).into();
        assert_eq!(said, ["C", "F♯", "C♯", "B♭", "B♭♭", "F♯♯"]);
    }

    fn names(notes: &[(u8, f64, f64)]) -> (i32, Vec<String>) {
        let song = crate::tests::song(notes);
        let bars = bars(&song, 192);
        let signatures = signatures(&song, &bars);
        let names = spell(&song, &bars, &signatures);
        let pitches = song.notes.iter().zip(names).map(|(n, f)| pitch(n.key, f));
        (signatures[0], pitches.collect())
    }

    #[test]
    fn names_octaves() {
        assert_eq!(pitch(60, 0), "c'");
        assert_eq!(pitch(61, 7), "cis'");
        assert_eq!(pitch(46, -2), "bes,");
        assert_eq!(pitch(59, -7), "ces'");
        assert_eq!(pitch(72, 12), "bis'");
        assert_eq!(key_command(2), "\\key d \\major");
        assert_eq!(key_command(-3), "\\key ees \\major");
    }

    #[test]
    fn finds_the_key() {
        // D major scale.
        let scale = [62, 64, 66, 67, 69, 71, 73, 74];
        let notes: Vec<_> = scale
            .iter()
            .enumerate()
            .map(|(i, k)| (*k, i as f64 / 2.0, 0.5))
            .collect();
        let (signature, names) = names(&notes);
        assert_eq!(signature, 2);
        assert_eq!(
            names,
            ["d'", "e'", "fis'", "g'", "a'", "b'", "cis''", "d''"]
        );
    }

    #[test]
    fn a_leading_note_is_a_sharp() {
        // Für Elise: E D♯ E D♯ E B D C A over an A minor chord.
        let keys = [76, 75, 76, 75, 76, 71, 74, 72, 69];
        let mut notes: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(i, k)| (*k, i as f64 / 4.0, 0.25))
            .collect();
        notes.extend([(45, 2.25, 1.0), (52, 2.25, 1.0), (57, 2.25, 1.0)]);
        let (signature, names) = names(&notes);
        assert_eq!(signature, 0);
        assert_eq!(names[1], "dis''");
    }
}
