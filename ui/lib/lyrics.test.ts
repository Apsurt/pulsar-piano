import { describe, expect, it } from "vitest";
import { fitLyrics, lineAt, lyricLines, splitLyrics } from "./lyrics";
import type { Song } from "./songs";

describe("pasting lyrics", () => {
  it("splits lines, words, syllables and holds", () => {
    const pieces = splitLyrics("Hel-lo world\n  sec-ond _ line ");
    expect(pieces.map((p) => (p.hold ? "_" : p.text))).toEqual(["Hel-", "lo", "world", "sec-", "ond", "_", "line"]);
    expect(pieces.filter((p) => p.line).map((p) => p.text)).toEqual(["Hel-", "sec-"]);
  });

  it("puts one syllable on each note from the cursor, holds skipping a note", () => {
    const starts = [0, 1, 1, 2, 3, 4, 5];
    const { lyrics, left } = fitLyrics(splitLyrics("la-la _ la\nmore words"), starts, 1);
    expect(lyrics).toEqual([
      { beat: 1, text: "la-", line: true },
      { beat: 2, text: "la" },
      { beat: 4, text: "la" },
      { beat: 5, text: "more", line: true },
    ]);
    expect(left).toBe(1);
  });
});

describe("instrumental breaks", () => {
  it("turns a line of holds into one empty syllable that takes all those notes", () => {
    const pieces = splitLyrics("la la\n_ _ _ _\nla");
    const { lyrics } = fitLyrics(pieces, [0, 1, 2, 3, 4, 5, 6], 0);
    expect(lyrics).toEqual([
      { beat: 0, text: "la", line: true },
      { beat: 1, text: "la" },
      { beat: 2, text: "", line: true },
      { beat: 6, text: "la", line: true },
    ]);
  });

  it("shows a break as one line lasting until the next words", () => {
    const song: Song = {
      version: 2,
      title: "t",
      artist: "",
      tempos: [{ beat: 0, bpm: 60 }],
      time_signatures: [{ beat: 0, numerator: 4, denominator: 4 }],
      tracks: [{ name: "Melody" }],
      notes: [],
      lyrics: [
        { beat: 0, text: "la", line: true },
        { beat: 2, text: "", line: true },
        { beat: 8, text: "la", line: true },
      ],
    };
    const lines = lyricLines(song);
    expect(lines.map((l) => l.instrumental)).toEqual([false, true, false]);
    expect(lines[1]).toMatchObject({ start: 2, end: 8 });
  });
});

describe("showing lyrics", () => {
  const song: Song = {
    version: 2,
    title: "t",
    artist: "",
    tempos: [{ beat: 0, bpm: 60 }],
    time_signatures: [{ beat: 0, numerator: 4, denominator: 4 }],
    tracks: [{ name: "Melody" }],
    notes: [],
    lyrics: [
      { beat: 4, text: "sec-", line: true },
      { beat: 0, text: "Hel-", line: true },
      { beat: 1, text: "lo" },
      { beat: 5, text: "ond" },
      { beat: 9, text: "end" },
    ],
  };

  it("groups syllables into timed lines, joining words", () => {
    const lines = lyricLines(song);
    expect(lines.map((l) => l.syllables.map((s) => s.text + (s.joined ? "" : " ")).join("").trim())).toEqual([
      "Hello",
      "second end",
    ]);
    expect(lines[0].syllables[0]).toMatchObject({ time: 0, end: 1, joined: true });
    // A syllable lights for at most a little over a second, even before a long gap.
    expect(lines[1].syllables[1]).toMatchObject({ time: 5, end: 6.2 });
  });

  it("fills each syllable over the note it's sung on, the last one too", () => {
    const sung: Song = {
      ...song,
      notes: [
        { key: 60, start: 0, length: 0.5, velocity: 90, track: 0 },
        { key: 48, start: 0, length: 4, velocity: 70, track: 1 },
        { key: 62, start: 1, length: 3, velocity: 90, track: 0 },
        { key: 64, start: 9, length: 0.25, velocity: 90, track: 0 },
      ],
    };
    const [first, second] = lyricLines(sung);
    // The shortest note at a beat wins (a long chord underneath doesn't stretch it).
    expect(first.syllables.map((s) => s.end)).toEqual([0.5, 4]);
    // The last syllable ends with its note, not some time later.
    expect(second.syllables.at(-1)).toMatchObject({ time: 9, end: 9.25 });
  });

  it("knows which line is being sung, a moment early", () => {
    const lines = lyricLines(song);
    expect([lineAt(lines, -1), lineAt(lines, 0), lineAt(lines, 3.8), lineAt(lines, 20)]).toEqual([-1, 0, 1, 1]);
  });
});
