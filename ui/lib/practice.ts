// Practice logic: where the song is, which notes are due, whether they were played, and which notes
// Pulsar plays itself. No drawing or audio here: sound goes out through `sound`.
import { barTimes, secondsAt, type Song } from "./songs";

/** wait: the song waits for you. tempo: it keeps going. listen: Pulsar plays it all for you. */
export type Mode = "wait" | "tempo" | "listen";
export type NoteState = "pending" | "hit" | "missed";

/** `track` indexes Song.tracks. */
export type PracticeNote = {
  key: number;
  start: number;
  end: number;
  velocity: number;
  track: number;
  /** Which finger plays it, 1 (thumb) to 5, if the song marks one. */
  finger?: number;
  state: NoteState;
};
/** Notes that start together: a chord, or a single note. */
export type Chord = { start: number; notes: PracticeNote[] };

/** A key you pressed during a pass, in song seconds. */
export type PlayedNote = {
  key: number;
  velocity: number;
  start: number;
  end: number;
  /** Wait mode: how long (real seconds) the song had been standing still when the key went down, and when it
   *  came up; 0 if it was moving. Takes from older versions don't have them. */
  startWait?: number;
  endWait?: number;
};
/** Everything you played in one pass, for reviewing it against the song. */
export type Recording = {
  mode: Mode;
  speed: number;
  /** The tracks you were playing. */
  tracks: number[];
  played: PlayedNote[];
  /** Wait mode: real seconds the song waited for you at each chord (by its start), where it waited. */
  waits: { start: number; seconds: number }[];
  /** Only part of the song was played: notes starting from `from` up to `to` (song seconds). */
  section?: { from: number; to: number };
};

/** Default real seconds from pressing play to the first note. */
export const DEFAULT_LEAD_IN = 2;
/** Notes starting within this many seconds of each other form one chord. */
const CHORD_SPREAD = 0.03;
/** Tempo mode: how far (real seconds) from a note's start a press still counts. */
const HIT_WINDOW = 0.18;
/** Wait mode: how early (real seconds) a press counts for the coming chord. */
const EARLY = 0.25;
/** With wrong keys silent, wait mode lets this many coming chords sound, so a quick next note isn't cut off. */
const SOUND_CHORDS = 2;
/** With wrong keys silent, tempo mode lets notes this far ahead (real seconds) sound already. */
const SOUND_AHEAD = 0.35;
/** Keys take their track's sound from this many coming chords. */
const ROUTE_CHORDS = 4;

/** The index of the time nearest `time`, or -1 if there are none. */
function nearest(times: number[], time: number): number {
  return times.reduce((best, t, i) => (best < 0 || Math.abs(t - time) < Math.abs(times[best] - time) ? i : best), -1);
}

export class Practice {
  readonly notes: PracticeNote[];
  readonly chords: Chord[];
  readonly bars: number[];
  readonly duration: number;
  /** Track names, and how many notes each has. */
  readonly tracks: { name: string; notes: number }[];
  /** When the first note starts, in song seconds. */
  readonly firstNote: number;

  /** Song position in seconds (at 100% speed). Negative during the lead-in. */
  time: number;
  /** The part being practiced, in song seconds: notes starting from `from`, up to `to`. The whole song by default. */
  from: number;
  to: number;
  finished = false;
  speed = 1;
  /** Real seconds between pressing play and the first note. */
  leadIn: number;
  /** Start over by itself at the end. */
  loop = false;
  /** Times the song has been played through, and the score of the last full pass. */
  passes = 0;
  lastScore: number | null = null;
  mode: Mode = "wait";
  /** The tracks you play; the rest aren't drawn and are left out of the score. */
  played: Set<number>;
  /** Listen mode: the tracks Pulsar plays (and draws). */
  heard: Set<number>;
  /** Pulsar plays the tracks you don't. */
  accompany = false;
  hits = 0;
  wrong = 0;
  /** performance.now() of the last wrong press per key, for a brief flash. */
  readonly wrongAt = new Float64Array(128);
  /** Plays a note out loud (velocity 0 releases it) in its track's sound: the notes Pulsar plays go out here. */
  sound: ((key: number, velocity: number, track: number) => void) | null = null;
  /** Called with what you played when a full pass ends (from the start, not seeked or listened to), or when
   *  you stop part of the way: then `section` is the part you got through. */
  onPass: ((recording: Recording) => void) | null = null;

  /** First chord not yet finished (wait mode) or not yet passed (tempo mode). */
  private cursor = 0;
  private _playing = false;
  /** Notes Pulsar is sounding now, and the first note it hasn't reached yet. */
  private readonly sounding = new Set<PracticeNote>();
  private autoCursor = 0;
  /** This pass so far: your presses (`end` NaN while held), the waits by chord index, and whether
   *  it's still a full pass (it started at the beginning and nothing jumped). After a jump it all starts
   *  again from there. */
  private take: PlayedNote[] = [];
  private readonly waits = new Map<number, number>();
  /** Real seconds the song has been standing still where it is now, waiting for you. */
  private stood = 0;
  private whole = true;
  /** Where these presses begin (song seconds), and how many there were at the last note you hit. */
  private takeFrom = 0;
  private takeHits = 0;

  constructor(song: Song, leadIn = DEFAULT_LEAD_IN) {
    this.notes = song.notes.map((n) => ({
      key: n.key,
      start: secondsAt(song, n.start),
      end: secondsAt(song, n.start + n.length),
      velocity: n.velocity,
      track: n.track,
      finger: n.finger,
      state: "pending" as NoteState,
    }));
    this.chords = [];
    for (const note of this.notes) {
      const last = this.chords.at(-1);
      if (last && note.start - last.start <= CHORD_SPREAD) last.notes.push(note);
      else this.chords.push({ start: note.start, notes: [note] });
    }
    const endBeat = Math.max(0, ...song.notes.map((n) => n.start + n.length));
    this.bars = barTimes(song, endBeat);
    this.duration = Math.max(0, ...this.notes.map((n) => n.end));
    this.tracks = song.tracks.map((t, i) => ({ name: t.name, notes: song.notes.filter((n) => n.track === i).length }));
    this.played = new Set(this.tracks.keys());
    this.heard = new Set(this.tracks.keys());
    this.firstNote = this.chords[0]?.start ?? 0;
    this.from = this.firstNote;
    this.to = this.duration;
    this.leadIn = Math.max(0, leadIn);
    this.time = this.startTime;
  }

  /** Where playback begins: the lead-in before the section's first note, in song seconds at the current speed. */
  get startTime(): number {
    return this.from - this.leadIn * this.speed;
  }

  /** Practicing part of the song rather than all of it. */
  get hasSection(): boolean {
    return this.from > this.firstNote + 0.001 || this.to < this.duration - 0.001;
  }

  /** Practice from `from` to `to` (song seconds, kept inside the song); stops and goes to the new start. */
  setSection(from: number, to: number) {
    this.to = Math.min(this.duration, Math.max(to, this.firstNote + 0.05));
    this.from = Math.min(Math.max(from, this.firstNote), this.to - 0.05);
    this.restart();
  }

  /** Moves just the end point; playing carries on (a pass already past it finishes). */
  setEnd(to: number) {
    this.to = Math.min(this.duration, Math.max(to, this.from + 0.05));
  }

  /** Where the whole song's timeline begins, whatever part is practiced: the lead-in before its first note. */
  get origin(): number {
    return this.firstNote - this.leadIn * this.speed;
  }

  /** When the notes on screen start, a chord counting once: what the part's start and end snap to. */
  get noteStarts(): number[] {
    return this.chords.filter((c) => c.notes.some((n) => this.shown.has(n.track))).map((c) => c.start);
  }

  /** The last note of the part, as an index into `noteStarts`. */
  get endNote(): number {
    return Math.max(0, this.noteStarts.findLastIndex((s) => s < this.to - 0.0005));
  }

  /** Starts the part on the note nearest `time`; past its end, the part goes to the end of the song. */
  startOn(time: number) {
    const i = nearest(this.noteStarts, time);
    if (i < 0) return;
    const from = i ? this.noteStarts[i] : this.firstNote;
    this.setSection(from, from >= this.to - 0.05 ? this.duration : this.to);
  }

  /** Ends the part with the note nearest `time`; before its start, the part goes from the start of the song. */
  endOn(time: number) {
    this.endWith(nearest(this.noteStarts, time));
  }

  /** Moves the end by a number of notes. With no end set yet, later counts from the part's first note, and
   *  earlier from the song's last. */
  moveEnd(notes: number) {
    const first = this.noteStarts.findIndex((s) => s >= this.from - 0.001);
    const base = this.to < this.duration - 0.001 || notes < 0 ? this.endNote : first;
    this.endWith(Math.max(first, base + notes));
  }

  /** The note rings out, and the next one is no longer in. */
  private endWith(i: number) {
    const starts = this.noteStarts;
    const start = starts[Math.min(i, starts.length - 1)];
    if (start === undefined) return;
    const next = starts[i + 1];
    const chord = this.chords.find((c) => c.start === start)!;
    const ends = chord.notes.filter((n) => this.shown.has(n.track)).map((n) => n.end);
    const to = next === undefined ? this.duration : Math.min(next, Math.max(start + 0.05, ...ends));
    if (start < this.from - 0.001) this.setSection(this.firstNote, to);
    else this.setEnd(to);
  }

  private inSection(note: PracticeNote): boolean {
    return note.start >= this.from - 0.001 && note.start < this.to;
  }

  get playing(): boolean {
    return this._playing;
  }

  /** Pausing also lets go of anything Pulsar is playing. */
  set playing(on: boolean) {
    this._playing = on;
    if (!on) this.silence();
  }

  private get atStart(): boolean {
    return !this.playing && this.time <= this.startTime + 1e-6;
  }

  setSpeed(speed: number) {
    const atStart = this.atStart;
    this.speed = speed;
    if (atStart) this.time = this.startTime;
  }

  setLeadIn(seconds: number) {
    const atStart = this.atStart;
    this.leadIn = Math.max(0, seconds);
    if (atStart) this.time = this.startTime;
  }

  /** The tracks on screen: the ones you play, or when listening, the ones you hear. */
  get shown(): Set<number> {
    return this.mode === "listen" ? this.heard : this.played;
  }

  /** On screen, and yours to play (or, when listening, to hear): on a shown track, in the section. */
  isActive(note: PracticeNote): boolean {
    return this.shown.has(note.track) && this.inSection(note);
  }

  /** Pulsar plays this note: the heard tracks when listening, the other tracks when accompanying. */
  isAuto(note: PracticeNote): boolean {
    if (!this.inSection(note)) return false;
    return this.mode === "listen" ? this.heard.has(note.track) : this.accompany && !this.played.has(note.track);
  }

  /** Whether Pulsar is sounding `key` right now (so its echo isn't taken for your press). */
  isAutoKey(key: number): boolean {
    for (const n of this.sounding) if (n.key === key) return true;
    return false;
  }

  /** Lets go of every note Pulsar is playing. */
  silence() {
    for (const n of this.sounding) this.sound?.(n.key, 0, n.track);
    this.sounding.clear();
  }

  /** The track each key you're about to play belongs to: the notes of the next few chords on the tracks you
   *  play, so each key can sound like its own track. Keys in none of them aren't listed. */
  keyTracks(): Map<number, number> {
    const out = new Map<number, number>();
    if (this.mode === "listen") return out;
    let first = this.cursor;
    if (this.mode === "wait") {
      this.nextChord();
      first = this.cursor;
    } else {
      const from = this.time - HIT_WINDOW * this.speed;
      first = this.chords.findIndex((c) => c.start >= from);
      if (first < 0) return out;
    }
    for (const chord of this.chords.slice(first, first + ROUTE_CHORDS))
      for (const n of chord.notes)
        if (this.isActive(n) && n.state === "pending" && !out.has(n.key)) out.set(n.key, n.track);
    return out;
  }

  get total(): number {
    return this.notes.filter((n) => this.isActive(n)).length;
  }

  /** For "wrong keys silent": the keys that may sound now (what's due, with some slack), or null for any key. */
  soundKeys(): number[] | null {
    if (!this.playing || this.finished || this.mode === "listen") return null;
    const keys = new Set<number>();
    const due = (n: PracticeNote) => this.isActive(n) && n.state === "pending";
    if (this.mode === "wait") {
      this.nextChord();
      for (const chord of this.chords.slice(this.cursor, this.cursor + SOUND_CHORDS))
        for (const n of chord.notes) if (due(n)) keys.add(n.key);
    } else {
      const from = this.time - HIT_WINDOW * this.speed;
      const to = this.time + (HIT_WINDOW + SOUND_AHEAD) * this.speed;
      for (const n of this.notes) if (n.start >= from && n.start <= to && due(n)) keys.add(n.key);
    }
    return [...keys].sort((a, b) => a - b);
  }

  /** Wait mode: the chord being waited for, once the song has reached it. */
  get waiting(): Chord | null {
    const chord = this.mode === "wait" ? this.nextChord() : undefined;
    return chord && this.time >= chord.start ? chord : null;
  }

  /** Advance by `dt` real seconds. Called once per frame. */
  update(dt: number) {
    if (!this.playing) return;
    let next = this.time + dt * this.speed;
    if (this.mode === "wait") {
      const chord = this.nextChord();
      // Only chords in the section hold the song up; past its end, the pass just finishes.
      const due = chord && chord.start < this.to ? chord : undefined;
      if (due && this.time >= due.start) this.waits.set(this.cursor, (this.waits.get(this.cursor) ?? 0) + dt);
      if (due && next >= due.start) next = due.start;
      this.stood = next > this.time ? 0 : this.stood + dt;
    } else if (this.mode === "tempo") {
      const late = next - HIT_WINDOW * this.speed;
      while (this.cursor < this.chords.length && this.chords[this.cursor].start < late) {
        for (const n of this.chords[this.cursor].notes) if (this.isActive(n) && n.state === "pending") n.state = "missed";
        this.cursor++;
      }
    }
    this.autoplay(this.time, next);
    this.time = next;
    if (this.time >= this.to + 0.5) {
      this.passes++;
      this.lastScore = this.total ? Math.round((this.hits / this.total) * 100) : 0;
      const recording = this.recording();
      if (recording) this.onPass?.(recording);
      if (this.loop) {
        this.restart();
        this.playing = true;
      } else {
        this.playing = false;
        this.finished = true;
      }
    }
  }

  /** A key went down (from any source). Ignored while paused: only play/pause starts the song. */
  press(key: number, velocity = 100) {
    if (this.finished || !this.playing || this.mode === "listen") return;
    this.take.push({ key, velocity, start: this.time, end: NaN });
    if (this.mode === "wait") {
      this.take[this.take.length - 1].startWait = this.stood;
      const chord = this.nextChord();
      if (!chord) return;
      const soon = (chord.start - this.time) / this.speed <= EARLY;
      const note = soon && chord.notes.find((n) => n.key === key && this.isActive(n) && n.state === "pending");
      if (note) {
        note.state = "hit";
        this.hits++;
        this.takeHits = this.take.length;
      } else {
        this.miss(key);
      }
      return;
    }
    let best: PracticeNote | null = null;
    let distance = HIT_WINDOW * this.speed;
    for (const n of this.notes) {
      const d = Math.abs(n.start - this.time);
      if (n.key === key && n.state === "pending" && this.isActive(n) && d <= distance) {
        best = n;
        distance = d;
      }
    }
    if (best) {
      best.state = "hit";
      this.hits++;
      this.takeHits = this.take.length;
    } else {
      this.miss(key);
    }
  }

  /** A key came up: ends the press it belongs to, if this pass recorded one. */
  release(key: number) {
    const note = this.take.findLast((n) => n.key === key && Number.isNaN(n.end));
    if (note) this.endPress(note);
  }

  private endPress(note: PlayedNote) {
    note.end = Math.max(note.start, this.time);
    if (note.startWait !== undefined) note.endWait = this.stood;
  }

  /** Jump to a song position; everything from there on is to be played again. */
  seek(time: number) {
    this.time = Math.min(Math.max(time, Math.min(this.startTime, this.firstNote - this.leadIn * this.speed)), this.duration);
    // Back at the start is a fresh pass; anywhere else, this pass is no longer a full one.
    this.newTake(this.time <= this.startTime + 1e-6);
    for (const n of this.notes) if (n.start >= this.time - 0.001) n.state = "pending";
    this.recount();
    this.cursor = this.chords.findIndex((c) => c.start >= this.time - 0.001);
    if (this.cursor < 0) this.cursor = this.chords.length;
    this.silence();
    this.autoCursor = this.notes.findIndex((n) => n.start >= this.time - 0.001);
    if (this.autoCursor < 0) this.autoCursor = this.notes.length;
    this.finished = false;
  }

  restart() {
    this.wrong = 0;
    this.playing = false;
    this.seek(this.startTime);
  }

  /** Stops and goes back to the start. What you played since the start (or since you last jumped) goes to
   *  `onPass`, unless you hadn't hit a note yet. */
  stop() {
    const played = this.soFar();
    this.restart();
    if (played) this.onPass?.(played);
  }

  private newTake(whole: boolean) {
    this.take = [];
    this.takeHits = 0;
    this.takeFrom = this.time;
    this.waits.clear();
    this.stood = 0;
    this.whole = whole;
  }

  setMode(mode: Mode) {
    this.mode = mode;
    this.seek(this.time);
  }

  /** Which tracks to play; unknown ones are dropped, and nothing selected means all of them. */
  setPlayed(tracks: Iterable<number>) {
    this.played = this.validTracks(tracks);
    this.recount();
    // A pass played on different tracks part of the way can't be compared fairly.
    if (this.time > this.startTime + 1e-6) this.newTake(false);
  }

  /** What this pass recorded, or null if it wasn't a full pass you played. Held keys end now. */
  private recording(): Recording | null {
    if (!this.whole || this.mode === "listen") return null;
    return this.record(this.take, this.hasSection ? { from: this.from, to: this.to } : undefined);
  }

  /** What you played of an unfinished pass, up to the last note you hit: what went by while you reached for
   *  the stop button isn't part of it. Null if you hit nothing. */
  private soFar(): Recording | null {
    if (this.finished || this.mode === "listen") return null;
    const from = Math.max(this.from, this.takeFrom);
    const mine = this.notes.filter((n) => this.isActive(n) && n.start >= from - 0.001);
    const last = mine.findLast((n) => n.state === "hit");
    if (!last) return null;
    const next = mine.find((n) => n.start > last.start + CHORD_SPREAD);
    // Every note was played, just not to the very end: that's a full pass.
    if (!next && this.whole) return this.recording();
    const to = Math.min(next?.start ?? this.to, Math.max(this.time, last.start + 0.05));
    return this.record(this.take.slice(0, this.takeHits), { from, to });
  }

  private record(played: PlayedNote[], section: Recording["section"]): Recording {
    for (const n of played) if (Number.isNaN(n.end)) this.endPress(n);
    return {
      mode: this.mode,
      speed: this.speed,
      tracks: [...this.played].sort((a, b) => a - b),
      played: played.map((n) => ({ ...n })),
      waits: [...this.waits].map(([chord, seconds]) => ({ start: this.chords[chord].start, seconds })),
      ...(section ? { section } : {}),
    };
  }

  /** Which tracks to hear in listen mode, the same way. */
  setHeard(tracks: Iterable<number>) {
    this.heard = this.validTracks(tracks);
  }

  private validTracks(tracks: Iterable<number>): Set<number> {
    const valid = [...tracks].filter((t) => t >= 0 && t < this.tracks.length);
    return new Set(valid.length ? valid : this.tracks.keys());
  }

  /** Pulsar's notes between two song times: ends first, so a repeated key sounds again. */
  private autoplay(from: number, to: number) {
    for (const n of this.sounding) {
      if (n.end > to && this.isAuto(n)) continue;
      this.sound?.(n.key, 0, n.track);
      this.sounding.delete(n);
    }
    while (this.autoCursor < this.notes.length && this.notes[this.autoCursor].start < to) {
      const n = this.notes[this.autoCursor++];
      if (n.start < from - 0.001 || !this.isAuto(n)) continue;
      // The same key starting again takes over from the note still sounding there; on another track it may
      // be another sound, which has to let go of it.
      for (const other of this.sounding) {
        if (other.key !== n.key) continue;
        if (other.track !== n.track) this.sound?.(other.key, 0, other.track);
        this.sounding.delete(other);
      }
      this.sound?.(n.key, n.velocity, n.track);
      this.sounding.add(n);
    }
  }

  private nextChord(): Chord | undefined {
    const done = (c: Chord) => c.notes.every((n) => !this.isActive(n) || n.state !== "pending");
    while (this.cursor < this.chords.length && done(this.chords[this.cursor])) this.cursor++;
    return this.chords[this.cursor];
  }

  private miss(key: number) {
    this.wrong++;
    this.wrongAt[key] = performance.now();
  }

  private recount() {
    this.hits = this.notes.filter((n) => n.state === "hit" && this.isActive(n)).length;
  }
}
