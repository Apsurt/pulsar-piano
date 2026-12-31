// Song library bridge and song timing. Mirrors crates/song.
import { invoke } from "@tauri-apps/api/core";
import type { Takes } from "./review";
import type { Engraving } from "./sheetMusic";

/** A part you can choose to play or leave out: a hand, a melody, an accompaniment. Without a `sound` it
 *  plays in the app's sound. */
export type Track = { name: string; sound?: TrackSound };
/** An instrument as `engine.instruments()` lists it and, for a plugin in PATCH_PLUGINS, one of its own sounds (a Patch id). */
export type TrackSound = { instrument: string; patch?: string };
/** `track` indexes Song.tracks. `finger`: which finger plays it, 1 (thumb) to 5 (little finger), if marked. */
export type SongNote = {
  key: number;
  start: number;
  length: number;
  velocity: number;
  track: number;
  finger?: number;
};
/** A syllable of the lyrics, on a beat. A trailing `-` joins it to the next one; `line` starts a new line.
 *  `singer` indexes Song.singers (none: the first). */
export type Lyric = {
  beat: number;
  text: string;
  line?: boolean;
  singer?: number;
};
export type Song = {
  version: number;
  title: string;
  artist: string;
  tempos: { beat: number; bpm: number }[];
  time_signatures: { beat: number; numerator: number; denominator: number }[];
  /** At least one. */
  tracks: Track[];
  notes: SongNote[];
  /** Sorted by beat, then singer; songs from before lyrics have none. */
  lyrics?: Lyric[];
  /** Who sings, for songs with more than one voice (a duet, a lead and a choir). None: one voice. */
  singers?: string[];
};
export type SongSummary = {
  id: string;
  title: string;
  artist: string;
  notes: number;
  seconds: number;
  tracks: number;
  /** Your best full pass, 0–100. */
  best: number | null;
  modified: number;
};
export type Imported = { songs: SongSummary[]; errors: string[] };

export const songs = {
  list: () => invoke<SongSummary[]>("list_songs"),
  get: (id: string) => invoke<Song>("get_song", { id }),
  /** The song as sheet music: these tracks, with or without its lyrics and the notes' names. */
  engrave: (id: string, tracks: number[], lyrics: boolean, names: boolean) =>
    invoke<Engraving>("engrave_song", { id, tracks, lyrics, names }),
  importDialog: () => invoke<Imported>("import_songs_dialog"),
  importFiles: (paths: string[]) => invoke<Imported>("import_song_files", { paths }),
  rename: (id: string, title: string, artist: string) => invoke<SongSummary>("rename_song", { id, title, artist }),
  remove: (id: string) => invoke("delete_song", { id }),
  /** Saves over `id`, or as a new song when `id` is null. */
  save: (id: string | null, song: Song) => invoke<SongSummary>("save_song", { id, song }),
  /** Your recorded passes of a song: latest, best and kept. */
  takes: (id: string) => invoke<Takes | null>("get_takes", { id }),
  saveTakes: (id: string, takes: Takes) => invoke("save_takes", { id, takes }),
};

export function blankSong(): Song {
  return {
    version: 2,
    title: "Untitled",
    artist: "",
    tempos: [{ beat: 0, bpm: 90 }],
    time_signatures: [{ beat: 0, numerator: 4, denominator: 4 }],
    tracks: [{ name: "Right hand" }, { name: "Left hand" }],
    notes: [],
    lyrics: [],
  };
}

/** Seconds from the start of the song to `beat`, following tempo changes (same as Song::seconds_at). */
export function secondsAt(song: Song, beat: number): number {
  let seconds = 0;
  for (let i = 0; i < song.tempos.length; i++) {
    const tempo = song.tempos[i];
    if (beat <= tempo.beat) break;
    const next = song.tempos[i + 1]?.beat ?? Infinity;
    seconds += ((Math.min(beat, next) - tempo.beat) * 60) / tempo.bpm;
  }
  return seconds;
}

/** Start time of every bar up to `endBeat`, in seconds. */
export function barTimes(song: Song, endBeat: number): number[] {
  const bars: number[] = [];
  const sigs = song.time_signatures;
  for (let i = 0; i < sigs.length; i++) {
    const beatsPerBar = (sigs[i].numerator * 4) / sigs[i].denominator;
    const until = Math.min(sigs[i + 1]?.beat ?? Infinity, endBeat);
    for (let beat = sigs[i].beat; beat < until; beat += beatsPerBar) bars.push(secondsAt(song, beat));
  }
  return bars;
}

export function formatTime(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

export type RGB = [number, number, number];

/** Track colours, in order; the first two match the old right (pulse) and left (amber) hands. */
const TRACK_COLORS: RGB[] = [
  [127, 212, 255],
  [255, 181, 71],
  [190, 150, 255],
  [110, 231, 183],
  [255, 128, 191],
  [214, 232, 110],
];

export const trackColor = (track: number): RGB => TRACK_COLORS[track % TRACK_COLORS.length];
export const trackCss = (track: number) => `rgb(${trackColor(track).join(",")})`;
