//! Finding the music again in LilyPond's drawing.
//!
//! The SVG it writes is lines and glyphs in colours, nothing more. So the source asks for noteheads, bar lines
//! and staves in colours that are numbers. Here they are read back, for where everything is, and swapped for
//! class names, so the app decides how it looks.

use std::fmt::Write;

use serde::Serialize;

pub const STAFF: u32 = 0x20_0001;
pub const FINGER: u32 = 0x20_0002;
pub const LYRIC: u32 = 0x20_0003;
/// Plus the notehead's place in the list of heads.
pub const HEAD: u32 = 0x40_0000;
/// Plus the tick it's at.
pub const BAR: u32 = 0x80_0000;

/// A notehead on the page. A tied note has several.
#[derive(Clone, Debug)]
pub struct Head {
    /// Indexes into `Song::notes`.
    pub ids: Vec<usize>,
    /// Where it's written, in beats.
    pub beat: f64,
    pub grace: bool,
    /// Its name, if names are wanted on the notes.
    pub label: Option<String>,
    pub shape: Shape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Solid,
    Half,
    Whole,
}

/// A drawn score. Everything is in the drawing's own units.
#[derive(Clone, Debug, Serialize)]
pub struct Engraving {
    pub width: f64,
    pub height: f64,
    /// SVG definitions the systems use.
    pub glyphs: String,
    /// The rows of music, from the top.
    pub systems: Vec<System>,
    /// Where each moment is, in order: to follow the song across the page.
    pub anchors: Vec<Anchor>,
}

/// One row of music: its staves' outer lines, and where they start and end.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct System {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
    /// What's drawn there, as the inside of an SVG the size of the whole page. In `currentColor`: noteheads
    /// are `.note` with `data-n` (indexes into the song's notes, separated by spaces); also `.staff`, `.bar`,
    /// `.finger` and `.lyric`. With their names on them they are `.name`
    /// too, and `.hollow` for half and whole notes.
    pub music: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Anchor {
    pub beat: f64,
    pub x: f64,
    /// Index into `Engraving::systems`.
    pub system: usize,
}

/// Reads LilyPond's SVG of a score with this many staves in each system. `name` keeps this drawing's glyphs
/// apart from another's on the same page.
pub fn read(svg: &str, heads: &[Head], staves: usize, name: &str) -> Result<Engraving, String> {
    let unread = || "LilyPond's drawing isn't laid out as expected".to_owned();
    let (start, rest) = svg.split_once("<defs>").ok_or_else(unread)?;
    let (glyphs, music) = rest.split_once("</defs>").ok_or_else(unread)?;
    let width = attribute(start, "width").ok_or_else(unread)?;
    let height = attribute(start, "height").ok_or_else(unread)?;

    // (y, left, right)
    let mut lines: Vec<(f64, f64, f64)> = Vec::new();
    // (tick, x, y)
    let mut bars: Vec<(u32, f64, f64)> = Vec::new();
    let mut found: Vec<(usize, f64)> = Vec::new();
    // (head, x, y)
    let mut named: Vec<(usize, f64, f64)> = Vec::new();
    // Each thing drawn, and its height.
    let mut drawn: Vec<(f64, String)> = Vec::new();
    for shape in shapes(music) {
        let Some((x, y)) = position(shape) else {
            continue;
        };
        let mut out = String::with_capacity(shape.len());
        if let Some((before, number, after)) = colour(shape) {
            out.push_str(before);
            out.push_str("currentColor\"");
            match number {
                STAFF => {
                    lines.extend(staff_line(shape));
                    out.push_str(" class=\"staff\"");
                }
                FINGER => out.push_str(" class=\"finger\""),
                LYRIC => out.push_str(" class=\"lyric\""),
                BAR.. => {
                    bars.push((number - BAR, x, y));
                    out.push_str(" class=\"bar\"");
                }
                HEAD.. => {
                    let i = (number - HEAD) as usize;
                    if let Some(h) = heads.get(i) {
                        found.push((i, x));
                        if h.label.is_some() {
                            named.push((i, x, y));
                            continue;
                        }
                        let ids: Vec<String> = h.ids.iter().map(usize::to_string).collect();
                        let _ = write!(out, " class=\"note\" data-n=\"{}\"", ids.join(" "));
                    }
                }
                _ => {}
            }
            out.push_str(after);
        } else {
            out.push_str(shape);
        }
        drawn.push((y, out.replace("glyph-", name)));
    }

    let per_system = 5 * staves;
    if lines.is_empty() || !lines.len().is_multiple_of(per_system) {
        return Err(unread());
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let space = lines[1].0 - lines[0].0;
    let mut systems: Vec<System> = lines
        .chunks(per_system)
        .map(|s| System {
            top: s[0].0,
            bottom: s[s.len() - 1].0,
            left: s.iter().map(|l| l.1).fold(f64::INFINITY, f64::min),
            right: s.iter().map(|l| l.2).fold(0.0, f64::max),
            music: String::new(),
        })
        .collect();
    // Last, so nothing is drawn over them.
    for (i, x, y) in named {
        if let Some(label) = &heads[i].label {
            drawn.push((y, named_head(&heads[i], label, x, y, space)));
        }
    }
    for (y, shape) in drawn {
        // Between two systems, whichever is nearer.
        let system = (1..systems.len())
            .find(|&i| y < (systems[i - 1].bottom + systems[i].top) / 2.0)
            .unwrap_or(systems.len());
        systems[system - 1].music.push_str(&shape);
    }
    Ok(Engraving {
        width,
        height,
        glyphs: glyphs.replace("glyph-", name),
        anchors: anchors(&systems, &bars, &found, heads, space),
        systems,
    })
}

/// A notehead with its name on it, instead of LilyPond's: a plain oval, as wide as the name needs. Hollow ones
/// are filled in, as the staff lines would run through the name.
fn named_head(head: &Head, label: &str, x: f64, y: f64, space: f64) -> String {
    let size = if head.grace { 0.75 * space } else { space };
    let whole = head.shape == Shape::Whole;
    let middle = x + if whole { 0.98 } else { 0.66 } * size;
    let (width, font) = match label.chars().count() {
        1 => (0.72, 0.94),
        2 => (0.86, 0.84),
        _ => (0.98, 0.66),
    };
    let hollow = head.shape != Shape::Solid;
    // A ring's line is drawn half outside it.
    let line = if hollow { 0.12 * size } else { 0.0 };
    let across = if whole { 1.0 } else { width } * size - line / 2.0;
    let up = 0.56 * size - line / 2.0;
    let font = font * size;
    let ids: Vec<String> = head.ids.iter().map(usize::to_string).collect();
    format!(
        "<g class=\"note name{}\" data-n=\"{}\">\
         <ellipse cx=\"{middle:.2}\" cy=\"{y:.2}\" rx=\"{across:.2}\" ry=\"{up:.2}\" stroke-width=\"{line:.2}\"/>\
         <text x=\"{middle:.2}\" y=\"{:.2}\" font-size=\"{font:.2}\" text-anchor=\"middle\">{label}</text></g>",
        if hollow { " hollow" } else { "" },
        ids.join(" "),
        // Capitals are 0.73 of the font's size: half of that below the middle.
        y + 0.365 * font,
    )
}

/// The drawing's shapes: a path on a line of its own, or a group of glyphs over several.
fn shapes(music: &str) -> impl Iterator<Item = &str> {
    let mut rest = music;
    std::iter::from_fn(move || {
        rest = rest.trim_start();
        let end = if rest.starts_with("<g") {
            rest.find("</g>")? + "</g>".len()
        } else if rest.starts_with("</") {
            return None;
        } else {
            rest.find("/>")? + "/>".len()
        };
        let (shape, after) = rest.split_at(end);
        rest = after;
        Some(shape)
    })
}

/// Where a shape is: its first glyph, or its path's first point.
fn position(shape: &str) -> Option<(f64, f64)> {
    if shape.starts_with("<g") {
        return attribute(shape, "x").zip(attribute(shape, "y"));
    }
    let &[x, y] = path(shape).first_chunk()?;
    let [a, b, c, d, e, f] = matrix(shape).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    Some((x * a + y * c + e, x * b + y * d + f))
}

/// The moments on the page: every notehead's, and bar lines where nothing starts.
fn anchors(
    systems: &[System],
    bars: &[(u32, f64, f64)],
    found: &[(usize, f64)],
    heads: &[Head],
    space: f64,
) -> Vec<Anchor> {
    let beat = |tick: u32| f64::from(tick) / 48.0;
    let mut out: Vec<Anchor> = Vec::new();
    // Bar lines are drawn on the staves, so their height says which system they're in. The last one of each is
    // where the next begins, which sorts the notes: high and low ones may be nearer another system.
    let mut ends = vec![0.0f64; systems.len()];
    for &(tick, x, y) in bars {
        let system = systems
            .iter()
            .position(|s| y <= s.bottom + space)
            .unwrap_or(systems.len() - 1);
        ends[system] = ends[system].max(beat(tick));
        out.push(Anchor {
            beat: beat(tick),
            x,
            system,
        });
    }
    // A note's moment is the middle of its head, not where it starts.
    let middle = 0.65 * space;
    let mut notes: Vec<Anchor> = Vec::new();
    for &(i, x) in found {
        let Head {
            beat, grace: false, ..
        } = heads[i]
        else {
            continue;
        };
        let system = ends
            .iter()
            .position(|&e| beat < e - 0.001)
            .unwrap_or(systems.len() - 1);
        notes.push(Anchor {
            beat,
            x: x + middle,
            system,
        });
    }
    let same = |a: &Anchor, b: &Anchor| a.system == b.system && (a.beat - b.beat).abs() < 0.001;
    let order = |a: &Anchor, b: &Anchor| {
        a.system
            .cmp(&b.system)
            .then(a.beat.total_cmp(&b.beat))
            .then(a.x.total_cmp(&b.x))
    };
    notes.sort_by(order);
    notes.dedup_by(|b, a| same(a, b));
    out.sort_by(order);
    out.dedup_by(|b, a| same(a, b));
    out.retain(|bar| {
        notes
            .binary_search_by(|n| {
                if same(n, bar) {
                    std::cmp::Ordering::Equal
                } else {
                    order(n, bar)
                }
            })
            .is_err()
    });
    out.extend(notes);
    // Rests at the start of a system: it still begins where the one before ended.
    for (i, s) in systems.iter().enumerate() {
        let start = if i == 0 { 0.0 } else { ends[i - 1] };
        let first = out
            .iter()
            .filter(|a| a.system == i)
            .min_by(|a, b| order(a, b))
            .copied();
        if let Some(first) = first.filter(|f| f.beat > start + 0.001) {
            let x = (first.x - 1.5 * space).min(s.left + 14.0 * space);
            out.push(Anchor {
                beat: start,
                x,
                system: i,
            });
        }
    }
    out.sort_by(order);
    out
}

/// Splits a line around its colour: up to the opening quote, the colour as a number, from after the closing
/// quote.
fn colour(line: &str) -> Option<(&str, u32, &str)> {
    let (before, rest) = line.split_once("rgb(")?;
    let (parts, after) = rest.split_once(")\"")?;
    let mut number = 0;
    for part in parts.split(',') {
        let percent: f64 = part.trim().strip_suffix('%')?.parse().ok()?;
        number = number * 256 + (percent * 2.55).round() as u32;
    }
    Some((before, number, after))
}

fn attribute(line: &str, name: &str) -> Option<f64> {
    let (_, rest) = line.split_once(&format!(" {name}=\""))?;
    rest.split_once('"')?.0.parse().ok()
}

/// The numbers in a path's `d`.
fn path(line: &str) -> Vec<f64> {
    let d = line
        .split_once(" d=\"")
        .and_then(|(_, rest)| rest.split_once('"'));
    d.map_or(Vec::new(), |(d, _)| {
        d.split(' ').filter_map(|n| n.parse().ok()).collect()
    })
}

fn matrix(line: &str) -> Option<[f64; 6]> {
    let (_, rest) = line.split_once("matrix(")?;
    let numbers = rest.split_once(')')?.0.split(',');
    let numbers: Vec<f64> = numbers.filter_map(|n| n.trim().parse().ok()).collect();
    numbers.try_into().ok()
}

/// A staff line's height, start and end.
fn staff_line(line: &str) -> Option<(f64, f64, f64)> {
    let (left, y) = position(line)?;
    let [a, _, _, _, e, _] = matrix(line)?;
    let end = *path(line).get(2)?;
    Some((y, left, end * a + e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colours_as_numbers() {
        let line = r#"<g fill="rgb(25.098039%, 0.392157%, 78.823529%)" fill-opacity="1">"#;
        assert_eq!(
            colour(line),
            Some(("<g fill=\"", 0x40_01c9, " fill-opacity=\"1\">"))
        );
    }

    /// Two systems of one staff: C at beat 0, a rest, D at beat 4 on the next system.
    #[test]
    fn finds_notes_and_bars() {
        let ink = |n: u32| {
            let part = |s: u32| f64::from(n >> s & 255) / 2.55;
            format!("rgb({:.6}%, {:.6}%, {:.6}%)", part(16), part(8), part(0))
        };
        let mut svg = String::from(
            "<svg width=\"300\" height=\"200\" viewBox=\"0 0 300 200\">\n<defs>\n<g id=\"glyph-0-1\"/>\n</defs>\n",
        );
        for y in [10, 11, 12, 13, 14, 30, 31, 32, 33, 34] {
            svg += &format!(
                "<path stroke=\"{}\" d=\"M 2 -{y} L 50 -{y} \" transform=\"matrix(5, 0, 0, -5, 0, 0)\"/>\n",
                ink(STAFF)
            );
        }
        for (tick, x, y) in [(192, 250, 70), (384, 240, 170)] {
            svg += &format!(
                "<path fill=\"{}\" d=\"M {x} {y} L {x} {} Z\"/>\n",
                ink(BAR + tick),
                y - 20
            );
        }
        // The D is so high it's nearer the first system.
        for (i, x, y) in [(0, 40, 60), (1, 50, 95)] {
            svg += &format!("<g fill=\"{}\" fill-opacity=\"1\">\n", ink(HEAD + i));
            svg += &format!("<use xlink:href=\"#glyph-0-1\" x=\"{x}\" y=\"{y}\"/>\n</g>\n");
        }
        svg += "</svg>\n";
        let heads = [(3, 0.0), (5, 4.0)].map(|(id, beat)| Head {
            ids: vec![id],
            beat,
            grace: false,
            label: (id == 5).then(|| "D".to_owned()),
            shape: Shape::Half,
        });
        let e = read(&svg, &heads, 1, "a-").unwrap();
        assert_eq!(e.systems.len(), 2);
        let first = &e.systems[0];
        assert_eq!((first.top, first.bottom), (50.0, 70.0));
        assert_eq!((first.left, first.right), (10.0, 250.0));
        let anchor = |beat, x, system| Anchor { beat, x, system };
        assert_eq!(
            e.anchors,
            [
                anchor(0.0, 43.25, 0),
                anchor(4.0, 250.0, 0),
                anchor(4.0, 53.25, 1),
                anchor(8.0, 240.0, 1)
            ]
        );
        // Drawn with the system it's nearest to.
        let note = r#"<g fill="currentColor" class="note" data-n="3" fill-opacity="1">"#;
        assert!(first.music.contains(note));
        // With its name on it, it's ours, not LilyPond's.
        let named = first
            .music
            .split_once(r#"<g class="note name hollow" data-n="5">"#);
        assert!(named.is_some_and(|(_, head)| head.contains(">D</text>")));
        assert_eq!(first.music.matches("data-n").count(), 2);
        assert!(first.music.contains("#a-0-1") && e.glyphs.contains("\"a-0-1\""));
        assert!(read(&svg, &heads, 3, "a-").is_err());
    }
}
