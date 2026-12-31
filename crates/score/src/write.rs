//! The LilyPond source for a song.

use std::cell::RefCell;
use std::fmt::Write;

use pulsar_song::Song;

use crate::ink::{self, Head, Shape};
use crate::meter::{Bar, QUARTER, Tick, duration, split_triplet, ticks};
use crate::rhythm::{Grace, Note, Region};
use crate::spelling::{key_command, label, pitch};
use crate::voices::Event;

/// A staff, ready to write.
pub struct Staff {
    pub name: String,
    pub grid: Vec<Region>,
    pub graces: Vec<Grace>,
    pub voices: [Vec<Event>; 2],
    /// The lower staff of a pair: its finger numbers go below.
    pub lower: bool,
}

/// Staves that belong together: a brace joins the two of a piano part.
pub struct Part {
    pub staves: Vec<Staff>,
}

pub struct Page<'a> {
    pub song: &'a Song,
    pub bars: &'a [Bar],
    /// Per bar.
    pub signatures: &'a [i32],
    /// Per note of the song.
    pub names: &'a [i32],
    pub parts: &'a [Part],
    pub lyrics: bool,
    /// Every note's name on its head, and everything larger, so the names can be read.
    pub labels: bool,
    /// The noteheads written so far; each is drawn in the colour of its place here.
    pub heads: RefCell<Vec<Head>>,
}

/// Page setup. LilyPond's fast SVG output carries no names for what it draws, only colours, so everything the
/// app wants to find again is drawn in a colour that is really a number: see [`crate::ink`].
const HEAD: &str = r##"\version "2.26.0"
#(define (ink number)
  (rgb-color (/ (quotient number 65536) 255)
             (/ (modulo (quotient number 256) 256) 255)
             (/ (modulo number 256) 255)))
n = #(define-music-function (number note) (integer? ly:music?)
  #{ \tweak NoteHead.color #(ink number) #note #})
#(define (bar-ink grob)
  (let ((when (grob::when grob)))
    (ink (+ BAR (if (ly:moment? when)
                    (max 0 (inexact->exact (round (* 192 (ly:moment-main when)))))
                    0)))))
#(set-global-staff-size SIZE)
\paper {
  page-breaking = #ly:one-page-breaking
  paper-width = 250\mm
  left-margin = 5\mm
  right-margin = 5\mm
  top-margin = 6\mm
  bottom-margin = 6\mm
  ragged-last = ##t
  print-page-number = ##f
  system-system-spacing.padding = #3
}
\header { tagline = ##f }
\layout {
  \context {
    \Score
    \numericTimeSignature
    \override StaffSymbol.color = #(ink STAFF)
    \override BarLine.color = #bar-ink
    \override Fingering.color = #(ink FINGER)
    \override LyricText.color = #(ink LYRIC)
    \override LyricSpace.minimum-distance = #1.2
    \override LyricHyphen.minimum-distance = #1.2
    \override TupletBracket.bracket-visibility = #'if-no-beam
    \override MetronomeMark.padding = #2
  }
}
"##;

impl Page<'_> {
    pub fn write(&self) -> String {
        let mut out = HEAD
            .replace("SIZE", if self.labels { "29" } else { "20" })
            .replace("BAR", &ink::BAR.to_string())
            .replace("STAFF", &ink::STAFF.to_string())
            .replace("FINGER", &ink::FINGER.to_string())
            .replace("LYRIC", &ink::LYRIC.to_string());
        let staves: usize = self.parts.iter().map(|p| p.staves.len()).sum();
        let named = self.parts.len() > 2;
        let indent = if named { 26 } else { 0 };
        let _ = write!(out, "\\paper {{ indent = {indent}\\mm }}\n\\score {{\n");
        out += if self.parts.len() > 2 {
            "\\new StaffGroup <<\n"
        } else if staves > 1 {
            "\\new PianoStaff <<\n"
        } else {
            "<<\n"
        };
        for (i, part) in self.parts.iter().enumerate() {
            let braced = self.parts.len() > 2 && part.staves.len() > 1;
            if braced {
                out += "\\new PianoStaff <<\n";
            }
            for (j, staff) in part.staves.iter().enumerate() {
                self.staff(&mut out, staff, named, (i, j) == (0, 0));
                if (i, j) == (0, 0) && self.lyrics {
                    self.words(&mut out);
                }
            }
            if braced {
                out += ">>\n";
            }
        }
        out += ">>\n}\n";
        out
    }

    fn staff(&self, out: &mut String, staff: &Staff, named: bool, top: bool) {
        out.push_str("\\new Staff ");
        if named && !staff.name.is_empty() {
            let _ = write!(
                out,
                "\\with {{ instrumentName = {} }} ",
                quoted(&staff.name)
            );
        }
        out.push_str("<<\n");
        let clefs = clefs(staff, self.bars);
        let side = if staff.lower { "down" } else { "up" };
        for voice in 0..2 {
            if voice == 1 && staff.voices[1].is_empty() {
                continue;
            }
            let _ = writeln!(
                out,
                "\\new Voice {{ \\set fingeringOrientations = #'({side})"
            );
            let mut style = "";
            for (i, bar) in self.bars.iter().enumerate() {
                if bar.len != bar.full() {
                    let _ = write!(out, "\\partial 4*{}/{QUARTER} ", bar.len);
                }
                if voice == 0 {
                    self.signs(out, i, &clefs, top);
                }
                let busy = |v: usize| sounding(&staff.voices[v], bar).next().is_some();
                let two = busy(0) && busy(1);
                let new = match (two, voice) {
                    (false, _) => "\\oneVoice ",
                    (true, 0) => "\\voiceOne ",
                    (true, _) => "\\voiceTwo ",
                };
                if new != style {
                    style = new;
                    out.push_str(new);
                }
                self.bar(out, staff, voice, bar, busy(voice), busy(1 - voice));
                out.push_str("|\n");
            }
            out.push_str("}\n");
        }
        out.push_str(">>\n");
    }

    /// Time and key signatures, clefs and tempo at the start of a bar.
    fn signs(&self, out: &mut String, i: usize, clefs: &[Clef], top: bool) {
        let bar = &self.bars[i];
        let before = i.checked_sub(1);
        let clef = clefs[i];
        let last = before.map(|b| clefs[b]);
        if last.map(Clef::sign) != Some(clef.sign()) {
            let _ = write!(out, "\\clef {} ", clef.sign());
        }
        if last.map_or(0, Clef::ottava) != clef.ottava() {
            let _ = write!(out, "\\ottava #{} ", clef.ottava());
        }
        if before.is_none_or(|b| self.signatures[b] != self.signatures[i]) {
            let _ = write!(out, "{} ", key_command(self.signatures[i]));
        }
        if bar.signature {
            let _ = write!(out, "\\time {}/{} ", bar.numerator, bar.denominator);
        }
        if top && let Some(bpm) = self.tempo_mark(i) {
            let (beat, quarters) = match (bar.numerator, bar.denominator) {
                (n, 8) if n > 3 && n % 3 == 0 => ("4.", 1.5),
                (_, 8) => ("8", 0.5),
                _ => ("4", 1.0),
            };
            let _ = write!(
                out,
                "\\tempo {beat} = {} ",
                (bpm / quarters).round().max(1.0)
            );
        }
    }

    /// The tempo to write at a bar: the first, and later ones that really are a new tempo (not a step of
    /// slowing down, which lasts less than a bar).
    fn tempo_mark(&self, i: usize) -> Option<f64> {
        let settled = |bar: &Bar| {
            let beat = f64::from(bar.start) / f64::from(QUARTER);
            let tempos = &self.song.tempos;
            let at = tempos.partition_point(|t| t.beat <= beat + 0.02).max(1) - 1;
            let next = tempos.get(at + 1).map_or(f64::INFINITY, |t| t.beat);
            let long = next - tempos[at].beat >= f64::from(bar.len) / f64::from(QUARTER) - 0.02;
            long.then_some(tempos[at].bpm)
        };
        if i == 0 {
            return Some(self.song.tempos[0].bpm);
        }
        let now = settled(&self.bars[i])?;
        let before = self.bars[1..i]
            .iter()
            .rev()
            .find_map(settled)
            .unwrap_or(self.song.tempos[0].bpm);
        ((now / before - 1.0).abs() > 0.04).then_some(now)
    }

    /// One voice's bar: its chords and the rests between them, with triplets grouped.
    fn bar(
        &self,
        out: &mut String,
        staff: &Staff,
        voice: usize,
        bar: &Bar,
        busy: bool,
        other: bool,
    ) {
        // LilyPond wants grace notes at a bar line in every voice at once, or it draws the line twice.
        if !self.has_grace(staff, voice, bar.start) {
            let most = self
                .parts
                .iter()
                .flat_map(|p| &p.staves)
                .flat_map(|s| &s.graces)
                .filter(|g| g.at == bar.start)
                .map(grace_length)
                .max();
            if let Some(length) = most {
                let _ = write!(out, "\\grace s4*{length}/{QUARTER} ");
            }
        }
        if !busy {
            let whole = voice == 0 && !other;
            if whole && bar.len == bar.full() {
                let _ = write!(out, "R1*{}/{} ", bar.numerator, bar.denominator);
            } else if !whole {
                let _ = write!(out, "s4*{}/{QUARTER} ", bar.len);
            } else {
                self.stretch(out, bar, bar.start, bar.end(), None, "r");
            }
            return;
        }
        // The lower voice's rests would only crowd the staff.
        let rest = if voice == 1 && other { "s" } else { "r" };
        let events: Vec<&Event> = sounding(&staff.voices[voice], bar).collect();
        let first = staff.grid.partition_point(|r| r.start < bar.start);
        let mut at = bar.start;
        for region in staff.grid[first..]
            .iter()
            .take_while(|r| r.start < bar.end())
        {
            // A triplet beat this voice has nothing uneven in is written as a normal one.
            let even = events.iter().flat_map(|e| [e.from, e.to]).all(|t| {
                t <= region.start
                    || t >= region.start + region.len
                    || (t - region.start) % (region.len / 4).max(1) == 0
            });
            if !region.triplet || even {
                continue;
            }
            self.events(out, staff, bar, &events, (at, region.start), None, rest);
            at = region.start + region.len;
            out.push_str("\\tuplet 3/2 { ");
            self.events(
                out,
                staff,
                bar,
                &events,
                (region.start, at),
                Some(*region),
                rest,
            );
            out.push_str("} ");
        }
        self.events(out, staff, bar, &events, (at, bar.end()), None, rest);
    }

    #[allow(clippy::too_many_arguments)]
    fn events(
        &self,
        out: &mut String,
        staff: &Staff,
        bar: &Bar,
        events: &[&Event],
        (from, to): (Tick, Tick),
        triplet: Option<Region>,
        rest: &str,
    ) {
        let mut at = from;
        for event in events.iter().filter(|e| e.from < to && e.to > from) {
            let start = event.from.max(from);
            if start > at {
                self.stretch(out, bar, at, start, triplet, rest);
            }
            if event.from >= from {
                for grace in staff.graces.iter().filter(|g| g.at == event.from) {
                    self.grace(out, grace);
                }
            }
            let end = event.to.min(to);
            for (a, b) in pieces(bar, start, end, triplet, false) {
                let shape = match written(b - a, triplet) / QUARTER {
                    0..2 => Shape::Solid,
                    2..4 => Shape::Half,
                    _ => Shape::Whole,
                };
                self.chord(out, &event.notes, a, a == event.from, shape, false);
                out.push_str(&length(b - a, triplet));
                if a == event.from && event.rolled() {
                    out.push_str("\\arpeggio");
                }
                out.push_str(if b < event.to { "~ " } else { " " });
            }
            at = end;
        }
        if at < to {
            self.stretch(out, bar, at, to, triplet, rest);
        }
    }

    /// Rests (or skips).
    fn stretch(
        &self,
        out: &mut String,
        bar: &Bar,
        from: Tick,
        to: Tick,
        triplet: Option<Region>,
        rest: &str,
    ) {
        for (a, b) in pieces(bar, from, to, triplet, true) {
            out.push_str(rest);
            out.push_str(&length(b - a, triplet));
            out.push(' ');
        }
    }

    fn chord(
        &self,
        out: &mut String,
        notes: &[Note],
        at: Tick,
        first: bool,
        shape: Shape,
        grace: bool,
    ) {
        out.push('<');
        for (i, n) in notes.iter().enumerate() {
            let mut heads = self.heads.borrow_mut();
            let number = ink::HEAD + heads.len() as u32;
            heads.push(Head {
                ids: n.ids.clone(),
                beat: f64::from(at) / f64::from(QUARTER),
                grace,
                label: self.labels.then(|| label(self.names[n.ids[0]])),
                shape,
            });
            let name = pitch(n.key, self.names[n.ids[0]]);
            let space = if i > 0 { " " } else { "" };
            let _ = write!(out, "{space}\\n {number} {name}");
            if let Some(finger) = n.finger.filter(|_| first) {
                let _ = write!(out, "-{finger}");
            }
        }
        out.push('>');
    }

    fn grace(&self, out: &mut String, grace: &Grace) {
        let chords: Vec<&[Note]> = grace
            .notes
            .chunk_by(|a, b| b.start - a.start <= 0.03)
            .collect();
        let single = chords.len() == 1;
        out.push_str(if single {
            "\\acciaccatura { "
        } else {
            "\\grace { "
        });
        for (i, chord) in chords.iter().enumerate() {
            self.chord(out, chord, grace.at, true, Shape::Solid, true);
            out.push_str(if single { "8" } else { "16" });
            if !single && i == 0 {
                out.push('[');
            } else if !single && i + 1 == chords.len() {
                out.push(']');
            }
            out.push(' ');
        }
        out.push_str("} ");
    }

    fn has_grace(&self, staff: &Staff, voice: usize, at: Tick) -> bool {
        staff.graces.iter().any(|g| g.at == at) && staff.voices[voice].iter().any(|e| e.from == at)
    }

    /// The lyrics under the top staff, a line of words per singer.
    fn words(&self, out: &mut String) {
        let end = self.bars.last().map_or(0, Bar::end);
        let mut starts: Vec<Tick> = self
            .parts
            .iter()
            .flat_map(|p| &p.staves)
            .flat_map(|s| s.voices.iter().flatten())
            .map(|e| e.from)
            .collect();
        starts.sort_unstable();
        // A syllable goes under the note it's sung on, even when the note was moved to the grid.
        let place = |beat: f64| {
            let at = ticks(beat);
            let i = starts.partition_point(|&s| s < at);
            let near = [i.checked_sub(1).map(|i| starts[i]), starts.get(i).copied()];
            near.into_iter()
                .flatten()
                .min_by_key(|s| (s - at).abs())
                .filter(|s| (s - at).abs() <= 9)
                .unwrap_or((at + 6) / 12 * 12)
        };
        for singer in 0..self.song.singers.len().max(1) {
            let mut sung: Vec<(Tick, String)> = Vec::new();
            for l in self.song.lyrics.iter().filter(|l| l.singer == singer) {
                let at = place(l.beat);
                match sung.last_mut() {
                    Some((last, text)) if *last >= at => {
                        if !text.is_empty() && !text.ends_with('-') {
                            text.push(' ');
                        }
                        text.push_str(l.text.trim());
                    }
                    _ => sung.push((at, l.text.trim().to_owned())),
                }
            }
            sung.retain(|(at, text)| !text.is_empty() && *at < end);
            if sung.is_empty() {
                continue;
            }
            out.push_str("\\new Lyrics \\lyricmode {\n");
            let name = self.song.singers.get(singer);
            let mut at = 0;
            let mut quiet = Tick::MAX;
            for (i, (from, text)) in sung.iter().enumerate() {
                if *from > at {
                    let _ = write!(out, "\\skip 4*{}/{QUARTER} ", from - at);
                }
                // Whoever comes in says who they are.
                if let Some(name) = name.filter(|_| quiet >= 8 * QUARTER) {
                    let _ = write!(out, "\\set stanza = {} ", quoted(name));
                }
                let next = sung.get(i + 1).map_or(end, |s| s.0);
                let until = next.min(from + 2 * QUARTER);
                let joined = text.ends_with('-') && i + 1 < sung.len();
                let word = if joined {
                    text.trim_end_matches('-')
                } else {
                    text
                };
                let _ = write!(out, "{}4*{}/{QUARTER} ", quoted(word), until - from);
                if joined {
                    out.push_str("-- ");
                }
                at = until;
                quiet = next - from;
                out.push_str(if i % 8 == 7 { "\n" } else { "" });
            }
            out.push_str("\n}\n");
        }
    }
}

fn grace_length(grace: &Grace) -> Tick {
    match grace
        .notes
        .chunk_by(|a, b| b.start - a.start <= 0.03)
        .count() as Tick
    {
        1 => QUARTER / 2,
        chords => chords * QUARTER / 4,
    }
}

/// The chords of a voice that sound during a bar.
fn sounding<'a>(voice: &'a [Event], bar: &Bar) -> impl Iterator<Item = &'a Event> + use<'a> {
    let (from, to) = (bar.start, bar.end());
    let first = voice.partition_point(|e| e.to <= from);
    voice[first..].iter().take_while(move |e| e.from < to)
}

/// `[from, to)` as lengths one note can show, in song time.
fn pieces(
    bar: &Bar,
    from: Tick,
    to: Tick,
    triplet: Option<Region>,
    rest: bool,
) -> Vec<(Tick, Tick)> {
    let Some(region) = triplet else {
        return bar.split(from, to, rest);
    };
    let written = |t: Tick| (t - region.start) * 3 / 2;
    split_triplet(region.len * 3 / 2, written(from), written(to), rest)
        .into_iter()
        .map(|(a, b)| (region.start + a * 2 / 3, region.start + b * 2 / 3))
        .collect()
}

/// How long it looks: in a triplet, half as long again as it sounds.
fn written(len: Tick, triplet: Option<Region>) -> Tick {
    if triplet.is_some() { len * 3 / 2 } else { len }
}

fn length(len: Tick, triplet: Option<Region>) -> String {
    let len = written(len, triplet);
    match duration(len) {
        Some(d) => d.to_owned(),
        // Nothing should be left that no note can show, but if it is, the bar still adds up.
        None => format!("4*{len}/{QUARTER}"),
    }
}

fn quoted(text: &str) -> String {
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clef {
    Treble,
    /// Treble, written an octave lower than it sounds.
    High,
    Bass,
    /// Bass, written an octave higher.
    Low,
}

impl Clef {
    const ALL: [Clef; 4] = [Clef::Treble, Clef::High, Clef::Bass, Clef::Low];

    fn sign(self) -> &'static str {
        match self {
            Clef::Treble | Clef::High => "treble",
            Clef::Bass | Clef::Low => "bass",
        }
    }

    fn ottava(self) -> i32 {
        match self {
            Clef::High => 1,
            Clef::Low => -1,
            _ => 0,
        }
    }

    /// How hard a key is to read in this clef. Ledger lines on the outside of a piano's two staves are normal;
    /// between them they mean the other clef would do better.
    fn effort(self, key: u8) -> f64 {
        // Steps of the white keys above middle C, about, as written.
        let step = (f64::from(key) - 60.0) * 7.0 / 12.0 - 7.0 * f64::from(self.ottava());
        let treble = self.sign() == "treble";
        let (bottom, top) = if treble { (2.0, 10.0) } else { (-10.0, -2.0) };
        let (lines, outside) = if step > top {
            ((step - top) / 2.0, treble)
        } else {
            (((bottom - step) / 2.0).max(0.0), !treble)
        };
        let easy = if outside { 3.5 } else { 2.0 };
        0.1 * lines + (lines - easy).max(0.0).powf(1.5)
    }
}

/// The clef for each bar: whatever reads best without changing all the time.
fn clefs(staff: &Staff, bars: &[Bar]) -> Vec<Clef> {
    let change = |a: Clef, b: Clef| match (a == b, a.sign() == b.sign()) {
        (true, _) => 0.0,
        (_, true) => 3.0,
        _ => 10.0,
    };
    let mut costs = [0.0f64; 4];
    let mut from: Vec<[usize; 4]> = Vec::new();
    for bar in bars {
        let mut came = [0; 4];
        let mut next = [0.0; 4];
        for (i, &clef) in Clef::ALL.iter().enumerate() {
            let over = |j: usize| costs[j] + change(Clef::ALL[j], clef);
            came[i] = (0..4)
                .min_by(|&a, &b| over(a).total_cmp(&over(b)).then((a != i).cmp(&(b != i))))
                .unwrap();
            let notes = staff
                .voices
                .iter()
                .flat_map(|v| sounding(v, bar))
                .flat_map(|e| &e.notes);
            let reading: f64 = notes.map(|n| clef.effort(n.key)).sum();
            next[i] = over(came[i]) + reading + if clef.ottava() == 0 { 0.0 } else { 2.5 };
        }
        costs = next;
        from.push(came);
    }
    let mut at = (0..4)
        .min_by(|&a, &b| costs[a].total_cmp(&costs[b]))
        .unwrap();
    let mut out = vec![Clef::Treble; bars.len()];
    for (bar, came) in from.iter().enumerate().rev() {
        out[bar] = Clef::ALL[at];
        at = came[at];
    }
    out
}
