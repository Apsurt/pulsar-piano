//! Writes songs out as sheet music: `cargo run -p pulsar-score --example engrave -- <lilypond.tar.gz> <out folder> <song.json>…`
//! With `NAMES=1`, the notes have their names on them.

use std::collections::HashSet;
use std::path::PathBuf;

use pulsar_score::{Lilypond, Options, write};
use pulsar_song::Song;

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let lilypond = args.next().expect("LilyPond's archive");
    let out = args.next().expect("a folder for the results");
    std::fs::create_dir_all(&out).unwrap();
    let lilypond = Lilypond::unpack(&lilypond, &out.join("lilypond"), out.join("cache")).unwrap();
    for path in args {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let song = Song::from_json(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let options = Options {
            tracks: (0..song.tracks.len()).collect(),
            lyrics: true,
            names: std::env::var_os("NAMES").is_some(),
        };
        let Some(score) = write(&song, &options) else {
            println!("{name}: no notes");
            continue;
        };
        std::fs::write(out.join(format!("{name}.ly")), &score.source).unwrap();
        let began = std::time::Instant::now();
        match score.engrave(&lilypond) {
            Ok(drawn) => {
                let took = began.elapsed().as_secs_f32();
                let music: String = drawn.systems.iter().map(|s| s.music.as_str()).collect();
                let shown: HashSet<usize> = music
                    .split("data-n=\"")
                    .skip(1)
                    .flat_map(|s| s.split('"').next().unwrap().split(' '))
                    .map(|id| id.parse().unwrap())
                    .collect();
                let back = drawn
                    .anchors
                    .windows(2)
                    .filter(|a| a[0].system == a[1].system && a[1].x <= a[0].x)
                    .count();
                println!(
                    "{name}: {} staves, {} systems, {} of {} notes, {back} steps back, {} kB, {took:.1} s",
                    score.staves,
                    drawn.systems.len(),
                    shown.len(),
                    song.notes.len(),
                    music.len() / 1000,
                );
                let (width, height, glyphs) = (drawn.width, drawn.height, &drawn.glyphs);
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {width} {height}"><defs>{glyphs}</defs>{music}</svg>"#
                );
                std::fs::write(out.join(format!("{name}.svg")), svg).unwrap();
                let json = serde_json::to_string(&drawn).unwrap();
                std::fs::write(out.join(format!("{name}.json")), json).unwrap();
            }
            Err(e) => println!("{name}: {e}"),
        }
    }
}
