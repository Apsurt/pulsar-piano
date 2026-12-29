// Per-frame state the canvas reads. Deliberately not reactive: it changes on every note.
import type { Practice } from "./practice";

export type Beam = { key: number; velocity: number; born: number; released: number | null };
export type Flare = { key: number; velocity: number; born: number };
/** falling, tape: drawn by the stage. sheet: SheetMusic.svelte, over it. */
export type SongView = "falling" | "tape" | "sheet";

export const live = {
  /** 0 = key up */
  velocity: new Uint8Array(128),
  /** 1 on press, decays after release */
  glow: new Float32Array(128),
  sustain: false,
  beams: [] as Beam[],
  flares: [] as Flare[],
  /** The song being practiced; the stage draws it instead of free-play beams. */
  practice: null as Practice | null,
  songView: "falling" as SongView,
  /** You scrolled away from where the song is: where to (song seconds; on sheet music, pixels down the page)
   *  and when. Null while the view follows the song. */
  look: null as { to: number; at: number } | null,
  /** The end of the practiced part (song seconds) while you're setting it, and when it last moved: the view
   *  shows it for a moment. */
  edge: null as { time: number; at: number } | null,
  /** The song time at a place in the falling notes or the tape (a note's start, if there's one there). */
  pick: null as ((clientX: number, clientY: number) => number | null) | null,
  /** Called for every note on/off (velocity 0) after the state above is updated; the editor uses it for step entry. */
  noteListener: null as ((key: number, velocity: number) => void) | null,
};

export function press(key: number, velocity: number) {
  const now = performance.now();
  release(key, now);
  live.velocity[key] = velocity;
  live.glow[key] = 1;
  if (!live.practice) live.beams.push({ key, velocity, born: now, released: null });
  live.flares.push({ key, velocity, born: now });
  if (live.beams.length > 600) live.beams.shift();
}

export function release(key: number, now = performance.now()) {
  live.velocity[key] = 0;
  for (const b of live.beams) if (b.key === key && b.released === null) b.released = now;
}

export const heldCount = () => live.velocity.reduce((n, v) => n + (v > 0 ? 1 : 0), 0);
