//! Serum 2's presets, so a track can pick one. A `.SerumPreset` is nearly Serum's own saved state: both
//! are an "XferJson" container (a JSON header, then the sound as zstd-compressed CBOR), but a preset's
//! sound also carries what only Serum's editor shows (browser, oscillator and filter panels, names), which
//! its audio processor won't take. So Pulsar keeps the rest, marks it the processor's, and hands that to
//! Serum as its saved state. Layout after serum2-preset-loader (MIT), checked by rendering through Serum.
//!
//! Container: `XferJson\0`, u64le JSON length, the JSON, u32le CBOR length, u32le format version, zstd(CBOR).
//! The JSON's `hash` is the MD5 of the compressed CBOR.

use std::io::Read;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::patches::{Patch, collect};

/// Pulsar's id for Serum 2 (the VST3 version).
pub const SERUM_ID: &str = "vst3:56534558667350736572756D20320000";

const MAGIC: &[u8] = b"XferJson\0";
/// What Pulsar's VST3 host keeps a plugin's saved state in: this, a version (1), the processor's part's
/// length and the editor's (none here: Serum starts its editor side fresh), then the parts.
const HOST_STATE: &[u8] = b"VST3HOST_STATE\0\0";
/// Parts of a preset's sound that are only for Serum's editor and browser.
const PRESET_ONLY: [&str; 14] = [
    "ClipPlayer",
    "Filter",
    "GranularOsc",
    "MultiSampleOsc",
    "Osc",
    "SerumGUI",
    "SpectralOsc",
    "WTOsc",
    "arpBankDisplayName",
    "clipBankDisplayName",
    "fileType",
    "presetAuthor",
    "presetDescription",
    "presetName",
];
/// How deep the CBOR may nest before Pulsar gives up on a file (Serum's go about six levels).
const DEPTH: u32 = 64;

/// The folders Serum keeps presets in on this platform; each folder in one is a collection ("Factory",
/// "User", a pack).
fn roots() -> Vec<PathBuf> {
    let env = |key: &str| std::env::var_os(key).map(PathBuf::from);
    let mut documents: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "windows")]
    if let Some(home) = env("USERPROFILE") {
        documents.push(home.join("Documents"));
        documents.push(home.join("OneDrive").join("Documents"));
    }
    #[cfg(not(target_os = "windows"))]
    documents.extend(env("HOME").map(|h| h.join("Documents")));
    let presets = |dir: PathBuf| dir.join("Serum 2 Presets").join("Presets");
    #[allow(unused_mut)]
    let mut out: Vec<PathBuf> = documents
        .into_iter()
        .map(|d| presets(d.join("Xfer")))
        .collect();
    #[cfg(target_os = "macos")]
    out.push(presets("/Library/Audio/Presets/Xfer Records".into()));
    out
}

/// Every Serum preset installed here, unsorted ([`crate::patches`] sorts them).
pub(crate) fn patches() -> Vec<Patch> {
    let mut out = Vec::new();
    for root in roots() {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for dir in entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()) {
            let Some(collection) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            collect(&collection, "SerumPreset", &dir, &dir, 6, &mut out);
        }
    }
    out
}

/// The saved state that starts Serum on the preset in `preset` (a `.SerumPreset` file's bytes).
pub(crate) fn state_of(preset: &[u8]) -> Option<Vec<u8>> {
    let container = Container::parse(preset)?;
    let header: Map<String, Value> = serde_json::from_slice(container.json).ok()?;
    if header.get("product").and_then(Value::as_str) != Some("Serum2") {
        return None;
    }
    let mut cbor = Vec::new();
    ruzstd::decoding::StreamingDecoder::new(container.payload)
        .ok()?
        .take(u64::from(container.size) + 1)
        .read_to_end(&mut cbor)
        .ok()?;
    if cbor.len() != container.size as usize {
        return None;
    }
    let sound = processor_sound(&cbor)?;
    let compressed =
        ruzstd::encoding::compress_to_vec(&sound[..], ruzstd::encoding::CompressionLevel::Fastest);

    // In key order, as Serum writes it (and whether or not serde_json keeps insertion order).
    let mut json = Map::new();
    json.insert("component".into(), "processor".into());
    let hash: String = md5(&compressed)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    json.insert("hash".into(), hash.into());
    for key in ["product", "productVersion", "url", "vendor", "version"] {
        if let Some(value) = header.get(key) {
            json.insert(key.into(), value.clone());
        }
    }
    let json = serde_json::to_vec(&json).ok()?;

    let mut part = MAGIC.to_vec();
    part.extend_from_slice(&(json.len() as u64).to_le_bytes());
    part.extend_from_slice(&json);
    part.extend_from_slice(&u32::try_from(sound.len()).ok()?.to_le_bytes());
    part.extend_from_slice(&container.version.to_le_bytes());
    part.extend_from_slice(&compressed);

    let mut state = HOST_STATE.to_vec();
    for n in [1, u32::try_from(part.len()).ok()?, 0] {
        state.extend_from_slice(&n.to_le_bytes());
    }
    state.extend_from_slice(&part);
    Some(state)
}

struct Container<'a> {
    json: &'a [u8],
    size: u32,
    version: u32,
    payload: &'a [u8],
}

impl<'a> Container<'a> {
    fn parse(data: &'a [u8]) -> Option<Self> {
        let rest = data.strip_prefix(MAGIC)?;
        let (length, rest) = rest.split_first_chunk::<8>()?;
        let length = usize::try_from(u64::from_le_bytes(*length)).ok()?;
        let json = rest.get(..length)?;
        let (size, rest) = rest.get(length..)?.split_first_chunk::<4>()?;
        let (version, payload) = rest.split_first_chunk::<4>()?;
        Some(Self {
            json,
            size: u32::from_le_bytes(*size),
            version: u32::from_le_bytes(*version),
            payload,
        })
    }
}

/// A preset's sound (a CBOR map) as Serum's processor keeps it: without the editor's parts and names,
/// marked `"component": "processor"`, keys in order. Everything kept is copied byte for byte.
fn processor_sound(cbor: &[u8]) -> Option<Vec<u8>> {
    let mut kept: Vec<(&str, Vec<u8>, Vec<u8>)> = Vec::new();
    for (key, key_item, value) in entries(cbor)? {
        if key == "component" || PRESET_ONLY.contains(&key) {
            continue;
        }
        let name = if key.starts_with("Macro") {
            Some("name")
        } else if key.starts_with("FXRack") {
            Some("displayName")
        } else {
            None
        };
        let value = match name.and_then(|name| without(value, name)) {
            Some(trimmed) => trimmed,
            None => value.to_vec(),
        };
        kept.push((key, key_item.to_vec(), value));
    }
    kept.push(("component", text("component"), text("processor")));
    kept.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = Vec::new();
    put_head(&mut out, 5, kept.len() as u64);
    for (_, key, value) in kept {
        out.extend_from_slice(&key);
        out.extend_from_slice(&value);
    }
    Some(out)
}

/// The CBOR map `map` without its entry `name`, or `None` if it isn't a map.
fn without(map: &[u8], name: &str) -> Option<Vec<u8>> {
    let kept: Vec<_> = entries(map)?
        .into_iter()
        .filter(|(key, ..)| *key != name)
        .collect();
    let mut out = Vec::new();
    put_head(&mut out, 5, kept.len() as u64);
    for (_, key, value) in kept {
        out.extend_from_slice(key);
        out.extend_from_slice(value);
    }
    Some(out)
}

/// An entry of a CBOR map: its key, the key's whole item, and the value's whole item.
type Entry<'a> = (&'a str, &'a [u8], &'a [u8]);

/// The entries of the CBOR map that is all of `map`. `None` if it isn't a map with text keys.
fn entries(map: &[u8]) -> Option<Vec<Entry<'_>>> {
    let (major, count, mut at) = head(map)?;
    if major != 5 {
        return None;
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let key_len = item_len(map.get(at..)?, DEPTH)?;
        let key_item = &map[at..at + key_len];
        at += key_len;
        let value_len = item_len(map.get(at..)?, DEPTH)?;
        out.push((as_text(key_item)?, key_item, &map[at..at + value_len]));
        at += value_len;
    }
    (at == map.len()).then_some(out)
}

/// The start of the CBOR item at the start of `b`: its major type, its argument, and how long that is.
fn head(b: &[u8]) -> Option<(u8, u64, usize)> {
    let first = *b.first()?;
    let (major, info) = (first >> 5, first & 31);
    let size = match info {
        0..=23 => return Some((major, u64::from(info), 1)),
        24 => 1,
        25 => 2,
        26 => 4,
        27 => 8,
        _ => return None, // indefinite lengths, which Serum doesn't write
    };
    let arg = b
        .get(1..1 + size)?
        .iter()
        .fold(0u64, |n, &x| n << 8 | u64::from(x));
    Some((major, arg, 1 + size))
}

/// How long the CBOR item at the start of `b` is, nesting no deeper than `depth`.
fn item_len(b: &[u8], depth: u32) -> Option<usize> {
    let depth = depth.checked_sub(1)?;
    let (major, arg, mut at) = head(b)?;
    match major {
        // Numbers, and simple values and floats (whose bytes are the argument).
        0 | 1 | 7 => {}
        2 | 3 => at = at.checked_add(usize::try_from(arg).ok()?)?,
        4 | 5 => {
            let items = if major == 5 { arg.checked_mul(2)? } else { arg };
            for _ in 0..items {
                at += item_len(b.get(at..)?, depth)?;
            }
        }
        _ => at += item_len(b.get(at..)?, depth)?, // a tag, then the item tagged
    }
    (at <= b.len()).then_some(at)
}

fn as_text(item: &[u8]) -> Option<&str> {
    let (major, length, at) = head(item)?;
    let bytes = item.get(at..at.checked_add(usize::try_from(length).ok()?)?)?;
    (major == 3).then(|| std::str::from_utf8(bytes).ok())?
}

fn text(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    put_head(&mut out, 3, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
    out
}

fn put_head(out: &mut Vec<u8>, major: u8, n: u64) {
    let major = major << 5;
    match n {
        0..=23 => out.push(major | n as u8),
        24..=0xff => out.extend_from_slice(&[major | 24, n as u8]),
        0x100..=0xffff => {
            out.push(major | 25);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        0x1_0000..=0xffff_ffff => {
            out.push(major | 26);
            out.extend_from_slice(&(n as u32).to_be_bytes());
        }
        _ => {
            out.push(major | 27);
            out.extend_from_slice(&n.to_be_bytes());
        }
    }
}

/// MD5 (RFC 1321), for the container's hash.
fn md5(data: &[u8]) -> [u8; 16] {
    const SHIFTS: [[u32; 4]; 4] = [
        [7, 12, 17, 22],
        [5, 9, 14, 20],
        [4, 11, 16, 23],
        [6, 10, 15, 21],
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((f64::from(i) + 1.0).sin().abs() * 4_294_967_296.0) as u32)
        .collect();
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_le_bytes());

    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in message.as_chunks::<64>().0 {
        let words: Vec<u32> = block
            .as_chunks::<4>()
            .0
            .iter()
            .map(|w| u32::from_le_bytes(*w))
            .collect();
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(words[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(SHIFTS[i / 16][i % 4]));
        }
        for (s, x) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(x);
        }
    }
    let mut out = [0u8; 16];
    for (chunk, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *chunk = s.to_le_bytes();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn md5_matches_the_rfc() {
        assert_eq!(hex(&md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(&md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(&md5(b"The quick brown fox jumps over the lazy dog")),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
        let long =
            b"12345678901234567890123456789012345678901234567890123456789012345678901234567890";
        assert_eq!(hex(&md5(long)), "57edf4a22be3c955ac49da2e2107b67a");
    }

    fn map(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = Vec::new();
        put_head(&mut out, 5, entries.len() as u64);
        for (key, value) in entries {
            out.extend(text(key));
            out.extend_from_slice(value);
        }
        out
    }

    fn container(json: &str, cbor: &[u8]) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend_from_slice(&(json.len() as u64).to_le_bytes());
        out.extend_from_slice(json.as_bytes());
        out.extend_from_slice(&(cbor.len() as u32).to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend(ruzstd::encoding::compress_to_vec(
            cbor,
            ruzstd::encoding::CompressionLevel::Fastest,
        ));
        out
    }

    #[test]
    fn turns_a_preset_into_serums_processor_state() {
        let volume = [0xfa, 0x3f, 0x00, 0x00, 0x00].to_vec(); // 0.5 as a 32-bit float
        let oscillator = map(&[("plainParams", map(&[("kParamVolume", volume)]))]);
        let sound = map(&[
            (
                "FXRack0",
                map(&[("FX", vec![0x80]), ("displayName", text(""))]),
            ),
            (
                "Macro0",
                map(&[("name", text("Wobble")), ("plainParams", text("default"))]),
            ),
            ("Oscillator0", oscillator.clone()),
            ("SerumGUI", map(&[])),
            ("fileType", text("SerumPreset")),
            ("presetName", text("Kids Lead")),
        ]);
        let header = r#"{"fileType":"SerumPreset","presetName":"Kids Lead","product":"Serum2","productVersion":"2.0.20","url":"https://xferrecords.com/","vendor":"Xfer Records","version":7.0}"#;

        let state = state_of(&container(header, &sound)).expect("a Serum preset");
        assert_eq!(&state[..16], HOST_STATE);
        let part_len = u32::from_le_bytes(state[20..24].try_into().unwrap()) as usize;
        assert_eq!(&state[16..20], &1u32.to_le_bytes());
        assert_eq!(&state[24..28], &0u32.to_le_bytes(), "no editor part");
        let part = &state[28..];
        assert_eq!(part.len(), part_len);

        let c = Container::parse(part).unwrap();
        let json: Map<String, Value> = serde_json::from_slice(c.json).unwrap();
        assert_eq!(json["component"], "processor");
        assert_eq!(json["productVersion"], "2.0.20");
        assert_eq!(json["version"], 7.0);
        assert!(!json.contains_key("presetName"));
        assert_eq!(json["hash"], hex(&md5(c.payload)));
        assert_eq!(c.version, 2);

        let mut cbor = Vec::new();
        ruzstd::decoding::StreamingDecoder::new(c.payload)
            .unwrap()
            .read_to_end(&mut cbor)
            .unwrap();
        assert_eq!(cbor.len(), c.size as usize);
        let expected = map(&[
            ("FXRack0", map(&[("FX", vec![0x80])])),
            ("Macro0", map(&[("plainParams", text("default"))])),
            ("Oscillator0", oscillator),
            ("component", text("processor")),
        ]);
        assert_eq!(cbor, expected);
    }

    #[test]
    fn leaves_other_files_alone() {
        let sound = map(&[("Oscillator0", map(&[]))]);
        let other = r#"{"product":"Vital","version":1.0}"#;
        assert_eq!(state_of(&container(other, &sound)), None, "another synth's");
        assert_eq!(state_of(b"CcnK not serum"), None, "no container");
        let mut cut = container(r#"{"product":"Serum2"}"#, &sound);
        cut.truncate(cut.len() - 3);
        assert_eq!(state_of(&cut), None, "cut short");
    }

    #[test]
    fn measures_nested_cbor() {
        let nested = map(&[
            ("a", vec![0x82, 0x01, 0xc1, 0x18, 0x20]),
            ("b", vec![0xfb; 9]),
        ]);
        assert_eq!(item_len(&nested, DEPTH), Some(nested.len()));
        assert_eq!(item_len(&nested[..nested.len() - 1], DEPTH), None);
        let deep = [vec![0x81; 100], vec![0x00]].concat();
        assert_eq!(item_len(&deep, DEPTH), None, "too deep");
    }
}
