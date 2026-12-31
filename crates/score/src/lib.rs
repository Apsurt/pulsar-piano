//! Sheet music: a song written out as LilyPond source, and LilyPond run on it.
//!
//! Songs say when each key goes down and up. Reading music needs more than that: note values, bars, rests,
//! voices, clefs, key signatures and note names. All of it is worked out here, from the notes alone.

mod engrave;
mod ink;
mod meter;
mod rhythm;
mod spelling;
mod voices;
mod write;

pub use engrave::Lilypond;
pub use ink::{Anchor, Engraving, System};

use pulsar_song::Song;
use rhythm::Note;
use write::{Page, Part, Staff};

/// What to put on the page.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Indexes into `Song::tracks`; tracks without notes are left out.
    pub tracks: Vec<usize>,
    pub lyrics: bool,
    /// Every note's name on its head.
    pub names: bool,
}

pub struct Score {
    /// LilyPond source.
    pub source: String,
    /// Staves in each system.
    pub staves: usize,
    heads: Vec<ink::Head>,
}

impl Score {
    /// Draws the score, ready for the app to show and follow.
    pub fn engrave(&self, lilypond: &Lilypond) -> Result<Engraving, String> {
        let svg = lilypond.engrave(&self.source)?;
        let name = format!("g{:06x}-", engrave::hash(&self.source) & 0xff_ffff);
        ink::read(&svg, &self.heads, self.staves, &name)
    }
}

/// Writes a song out as sheet music. None if the tracks have no notes.
pub fn write(song: &Song, options: &Options) -> Option<Score> {
    let mut tracks: Vec<(usize, Vec<Note>)> = (0..song.tracks.len())
        .filter(|t| options.tracks.contains(t))
        .map(|t| (t, staff_notes(song, |n| n.track == t)))
        .filter(|(_, notes)| !notes.is_empty())
        .collect();
    if let [(_, a), (_, b)] = &tracks[..]
        && average_key(a) < average_key(b)
    {
        tracks.reverse();
    }
    let end = tracks.iter().map(|(_, n)| rhythm::last_tick(n)).max()?;
    // Bars, key and names come from the whole song, so they don't depend on the tracks picked.
    let bars = meter::bars(song, end);
    let all_bars = meter::bars(song, rhythm::last_tick(&staff_notes(song, |_| true)));
    let signatures = spelling::signatures(song, &all_bars);
    let names = spelling::spell(song, &all_bars, &signatures);

    let pair = tracks.len() == 2;
    let parts: Vec<Part> = tracks
        .into_iter()
        .enumerate()
        .map(|(i, (track, notes))| {
            let name = song.tracks[track].name.clone();
            let hands = match both_hands(&notes, pair) {
                true => split_hands(notes),
                false => vec![notes],
            };
            let staves = hands
                .into_iter()
                .enumerate()
                .map(|(hand, mut notes)| {
                    let (grid, graces) = rhythm::quantize(&mut notes, &bars);
                    Staff {
                        name: if hand == 0 {
                            name.clone()
                        } else {
                            String::new()
                        },
                        grid,
                        graces,
                        voices: voices::separate(&notes, &bars),
                        lower: hand > 0 || (pair && i > 0),
                    }
                })
                .collect();
            Part { staves }
        })
        .collect();
    let page = Page {
        song,
        bars: &bars,
        signatures: &signatures,
        names: &names,
        parts: &parts,
        lyrics: options.lyrics,
        labels: options.names,
        heads: Default::default(),
    };
    Some(Score {
        source: page.write(),
        heads: page.heads.into_inner(),
        staves: parts.iter().map(|p| p.staves.len()).sum(),
    })
}

/// The song's notes that pass `keep`, sorted by start, ready to be put on a staff.
fn staff_notes(song: &Song, keep: impl Fn(&pulsar_song::Note) -> bool) -> Vec<Note> {
    song.notes
        .iter()
        .enumerate()
        .filter(|(_, n)| keep(n))
        .map(|(i, n)| Note {
            ids: vec![i],
            key: n.key,
            finger: n.finger,
            start: n.start.max(0.0),
            end: n.start.max(0.0) + n.length,
            from: 0,
            to: 0,
            rolled: false,
        })
        .collect()
}

fn average_key(notes: &[Note]) -> f64 {
    notes.iter().map(|n| f64::from(n.key)).sum::<f64>() / notes.len().max(1) as f64
}

/// Whether one track holds what two hands play, and so needs two staves: low and high notes near each other,
/// in most bars. Of a pair of tracks, each is taken for a hand unless it's too wide for one.
fn both_hands(notes: &[Note], pair: bool) -> bool {
    let most = |parts: Vec<&[Note]>, test: &dyn Fn(&[Note]) -> bool| {
        parts.iter().filter(|p| test(p)).count() * 2 >= parts.len()
    };
    let bars = notes.chunk_by(|a, b| (a.start / 4.0).floor() == (b.start / 4.0).floor());
    // Sounding together: a single line can wander that far too.
    let ranges = most(bars.collect(), &|bar| {
        bar.iter().filter(|low| low.key < 57).any(|low| {
            bar.iter()
                .any(|n| n.key > 62 && n.start < low.end - 0.1 && low.start < n.end - 0.1)
        })
    });
    let chords = notes.chunk_by(|a, b| b.start - a.start <= 0.03);
    let wide = |chord: &[Note]| {
        let keys = chord.iter().map(|n| n.key);
        keys.clone().max() > keys.min().map(|k| k + 19)
    };
    ranges && (!pair || most(chords.collect(), &wide))
}

/// Splits a track into a right and a left hand: around middle C, but chords break at their widest gap.
fn split_hands(notes: Vec<Note>) -> Vec<Vec<Note>> {
    let mut hands = vec![Vec::new(), Vec::new()];
    for chord in notes.chunk_by(|a, b| b.start - a.start <= 0.03) {
        let mut chord = chord.to_vec();
        chord.sort_by_key(|n| n.key);
        let span = chord[chord.len() - 1].key - chord[0].key;
        let split = if span > 12 {
            chord
                .windows(2)
                .max_by_key(|w| {
                    let middle = (i32::from(w[0].key) + i32::from(w[1].key)) / 2;
                    i32::from(w[1].key - w[0].key) - (middle - 60).abs() / 3
                })
                .map_or(60, |w| w[1].key)
        } else if average_key(&chord) >= 60.0 {
            0
        } else {
            128
        };
        for n in chord {
            hands[usize::from(n.key < split)].push(n);
        }
    }
    hands.retain(|h| !h.is_empty());
    hands
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4/4 song in one track, from (key, start, length).
    pub fn song(notes: &[(u8, f64, f64)]) -> Song {
        let notes: Vec<String> = notes
            .iter()
            .map(|(k, s, l)| format!(r#"{{"key":{k},"start":{s},"length":{l},"velocity":80}}"#))
            .collect();
        Song::from_json(&format!(
            r#"{{"version":2,"title":"t","tempos":[],"time_signatures":[],"tracks":[{{"name":"Piano"}}],"notes":[{}]}}"#,
            notes.join(",")
        ))
        .unwrap()
    }

    /// The music alone: no page setup, note tags or commands' noise.
    fn music(song: &Song) -> String {
        let options = Options {
            tracks: (0..song.tracks.len()).collect(),
            lyrics: true,
            ..Options::default()
        };
        let source = write(song, &options).unwrap().source;
        let music = source.split("\\score").nth(1).unwrap();
        let mut out = String::new();
        let mut words = music.split(' ').peekable();
        while let Some(word) = words.next() {
            if let Some(open) = word.strip_suffix("\\n") {
                // `\n number pitch`
                words.next();
                out += open;
            } else {
                out += word;
                out.push(' ');
            }
        }
        out
    }

    #[test]
    fn writes_a_bar() {
        let music = music(&song(&[
            (60, 0.0, 1.0),
            (64, 0.0, 1.0),
            (67, 1.5, 1.0),
            (72, 3.0, 0.5),
        ]));
        assert!(
            music.contains("\\clef treble \\key c \\major \\time 4/4 \\tempo 4 = 120"),
            "{music}"
        );
        assert!(
            music.contains("<c' e'>4 r8 <g'>8~ <g'>8 r8 <c''>8 r8 |"),
            "{music}"
        );
    }

    #[test]
    fn ties_over_the_bar_line() {
        let music = music(&song(&[(60, 0.0, 3.0), (62, 3.0, 2.0), (64, 5.0, 3.0)]));
        assert!(music.contains("<c'>2. <d'>4~ |\n<d'>4 <e'>2. |"), "{music}");
    }

    #[test]
    fn words_go_under_their_notes() {
        let mut song = song(&[(60, 0.0, 1.0), (62, 1.0, 1.0), (64, 2.0, 2.0)]);
        song.lyrics = [(0.0, "Hel-"), (1.0, "lo"), (2.0, "\"you\"")]
            .map(|(beat, text)| pulsar_song::Lyric {
                beat,
                text: text.into(),
                line: false,
                singer: 0,
            })
            .to_vec();
        let music = music(&song);
        assert!(
            music.contains(r#""Hel"4*48/48 -- "lo"4*48/48 "\"you\""4*96/48"#),
            "{music}"
        );
    }

    #[test]
    fn a_track_for_both_hands_gets_two_staves() {
        let mut notes = Vec::new();
        for i in 0..8 {
            let at = f64::from(i);
            notes.extend([(40, at, 1.0), (76, at, 1.0)]);
        }
        let options = Options {
            tracks: vec![0],
            lyrics: false,
            ..Options::default()
        };
        let line: Vec<_> = (0..16)
            .map(|i| (50 + i % 2 * 20, f64::from(i), 1.0))
            .collect();
        assert_eq!(write(&song(&line), &options).unwrap().staves, 1);
        let score = write(&song(&notes), &options).unwrap();
        assert_eq!(score.staves, 2);
        assert!(score.source.contains("\\clef bass"));
        assert!(
            write(
                &song(&notes),
                &Options {
                    tracks: vec![],
                    lyrics: false,
                    ..Options::default()
                }
            )
            .is_none()
        );
    }
}
