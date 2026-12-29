//! Lists the CLAP instruments installed here, then plays a chord through one, offline, and prints how loud
//! it came out: `cargo run -p pulsar-plugins --example surge -- [plugin name]` (Surge XT by default).

use std::sync::Arc;

use pulsar_engine::MidiEvent;
use pulsar_plugins::{PluginHost, scan};

const SAMPLE_RATE: u32 = 48_000;
const BLOCK: usize = 512;

fn main() -> Result<(), String> {
    let wanted = std::env::args().nth(1).unwrap_or_else(|| "Surge XT".into());
    let plugins = scan(None);
    for p in &plugins {
        println!("found {} by {} ({})", p.name, p.vendor, p.id);
    }
    let plugin = plugins
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(&wanted))
        .ok_or(format!("{wanted} isn't installed"))?;

    let mut host = PluginHost::new(Arc::new(|| {}), None)?;
    let (_, mut instrument) = host.load(plugin, SAMPLE_RATE)?;
    let (mut left, mut right) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
    let mut peak = 0.0f32;
    let chord = [60, 64, 67];
    // About two seconds: the chord starts after a few blocks and is let go of after a second or so.
    for block in 0..200 {
        if block == 5 {
            for key in chord {
                instrument.handle(MidiEvent::NoteOn {
                    channel: 0,
                    key,
                    velocity: 100,
                });
            }
        }
        if block == 100 {
            for key in chord {
                instrument.handle(MidiEvent::NoteOff {
                    channel: 0,
                    key,
                    velocity: 0,
                });
            }
        }
        instrument.render(&mut left, &mut right);
        peak = left.iter().chain(&right).fold(peak, |p, s| p.max(s.abs()));
        host.service();
    }
    println!("{}: peak level of a C major chord {peak:.3}", plugin.name);

    // Shut down the way the engine does: retire on the audio thread, drop, let the host finish up.
    instrument.retire();
    drop(instrument);
    host.service();
    Ok(())
}
