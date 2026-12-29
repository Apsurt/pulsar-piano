// Lyrics: syllables on beats. Pasted text is spread over a track's notes, one syllable per note; the
// practice screen shows it line by line, filling each syllable as the song reaches it.
import { secondsAt, type Lyric, type Song } from "./songs";

/** One piece of pasted lyrics: a syllable, or a hold (`_`) that lets the previous one carry on a note. */
export type Piece = { text: string; line: boolean; hold: boolean };

/** One line per line of text; spaces split words, `-` splits syllables (and stays on the one before it,
 *  so the word can be put back together), a lone `_` holds a note. A line of nothing but `_` is an
 *  instrumental break: an empty syllable (shown as three dots) on its first note, the rest held. */
export function splitLyrics(text: string): Piece[] {
  const pieces: Piece[] = [];
  for (const raw of text.split(/\r?\n/)) {
    let line = true;
    if (/^[_\s]+$/.test(raw) && raw.includes("_")) {
      const holds = raw.replace(/\s/g, "").length;
      pieces.push({ text: "", line: true, hold: false });
      for (let i = 1; i < holds; i++) pieces.push({ text: "", line: false, hold: true });
      continue;
    }
    for (const word of raw.trim().split(/\s+/).filter(Boolean)) {
      if (/^_+$/.test(word)) {
        for (let i = 0; i < word.length; i++) pieces.push({ text: "", line: false, hold: true });
        continue;
      }
      for (const syllable of word.split(/(?<=-)/)) {
        if (!syllable || syllable === "-") continue;
        pieces.push({ text: syllable, line, hold: false });
        line = false;
      }
    }
  }
  return pieces;
}

/** Puts one piece on each note start (beats, sorted) from `from` on. `left` counts pieces that ran out of
 *  notes; `next` is the note start after the last one used, where more lyrics would go. */
export function fitLyrics(
  pieces: Piece[],
  starts: number[],
  from: number,
): { lyrics: Lyric[]; left: number; next: number | null } {
  const slots = [...new Set(starts)].filter((b) => b >= from - 1e-6).sort((a, b) => a - b);
  const lyrics: Lyric[] = [];
  let used = 0;
  for (const piece of pieces) {
    if (used >= slots.length) break;
    if (!piece.hold) lyrics.push(piece.line ? { beat: slots[used], text: piece.text, line: true } : { beat: slots[used], text: piece.text });
    used++;
  }
  return { lyrics, left: pieces.length - used, next: slots[used] ?? null };
}

/** A syllable to show, in song seconds. `joined`: the word goes on into the next syllable (no space). */
export type Sung = { time: number; end: number; text: string; joined: boolean };
/** `instrumental`: a break with no words, shown as three dots that fill over it. `singer` indexes
 *  Song.singers (0 when there are none). */
export type LyricLine = {
  start: number;
  end: number;
  syllables: Sung[];
  instrumental: boolean;
  singer: number;
};

/** A syllable is lit from its start to the next one's, but not for longer than this (seconds). */
const LONGEST = 1.2;
/** A break at the very end has nothing after it to say how long it is. */
const LAST_BREAK = 4;
/** Lines show up this much before they're sung (seconds). */
const EARLY = 0.25;

/** The song's lyrics as lines with times, sorted by start. Each singer's lyrics make their own lines, so
 *  people singing at once (a duet, a choir answering) get lines that overlap in time. */
export function lyricLines(song: Song): LyricLine[] {
  // The note each syllable is sung on (the shortest starting there, so a long chord doesn't stretch it).
  const noteEnd = new Map<number, number>();
  for (const n of song.notes) noteEnd.set(n.start, Math.min(noteEnd.get(n.start) ?? Infinity, n.start + n.length));
  const voices = new Map<number, Lyric[]>();
  for (const lyric of song.lyrics ?? []) {
    const singer = lyric.singer ?? 0;
    voices.set(singer, [...(voices.get(singer) ?? []), lyric]);
  }
  const lines: LyricLine[] = [];
  for (const [singer, lyrics] of voices) {
    lyrics.sort((a, b) => a.beat - b.beat);
    let line: LyricLine | undefined;
    for (const [i, lyric] of lyrics.entries()) {
      const time = secondsAt(song, lyric.beat);
      const empty = lyric.text === "";
      if (lyric.line || !line) {
        line = {
          start: time,
          end: time,
          syllables: [],
          instrumental: empty,
          singer,
        };
        lines.push(line);
      }
      const next = lyrics[i + 1];
      const nextTime = next ? secondsAt(song, next.beat) : Infinity;
      // A break lasts until the next words. A syllable fills over its note (held notes fill slowly), never past
      // the next syllable; with no note under it, only briefly.
      const sungEnd = noteEnd.has(lyric.beat) ? secondsAt(song, noteEnd.get(lyric.beat)!) : time + LONGEST;
      const end = empty ? (next ? nextTime : time + LAST_BREAK) : Math.min(nextTime, sungEnd);
      const joined = lyric.text.endsWith("-");
      line.syllables.push({
        time,
        end,
        text: joined ? lyric.text.slice(0, -1) : lyric.text,
        joined,
      });
      line.end = end;
    }
  }
  lines.sort((a, b) => a.start - b.start || a.singer - b.singer);
  // A break is over when anyone starts singing again, not only the singer it belongs to.
  for (const [i, line] of lines.entries()) {
    const next = lines.slice(i + 1).find((l) => l.start > line.start);
    if (!line.instrumental || !next || next.start >= line.end) continue;
    line.end = line.syllables[0].end = next.start;
  }
  return lines;
}

/** Which lines are lit at `time` (each shown a moment early): every line still being sung, and the latest
 *  one to start even when it's over, until the next. `current` is the first of them, where the column sits;
 *  -1 before the first line. */
export function lyricsAt(lines: LyricLine[], time: number): { current: number; lit: Set<number> } {
  let latest = -1;
  for (let i = 0; i < lines.length && lines[i].start <= time + EARLY; i++) latest = i;
  const lit = new Set<number>();
  for (let i = 0; i < latest; i++) if (lines[i].end > time + EARLY) lit.add(i);
  if (latest >= 0) lit.add(latest);
  return { current: lit.size ? Math.min(...lit) : -1, lit };
}

/** The line the column follows at `time`: the earliest one still being sung, or -1 before the first. */
export function lineAt(lines: LyricLine[], time: number): number {
  return lyricsAt(lines, time).current;
}
