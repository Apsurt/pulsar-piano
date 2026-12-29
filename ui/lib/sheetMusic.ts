// Following a song across its sheet music: where a moment is on the page, and which moment a place is.
// The page itself comes from crates/score, in the drawing's own units.
import { secondsAt, type Song } from "./songs";

/** One row of music: its staves' outer lines, and what's drawn there (the inside of an SVG the size of the
 *  whole page). Noteheads are `.note` with `data-n`: indexes into Song.notes, separated by spaces. */
export type System = { top: number; bottom: number; left: number; right: number; music: string };
/** Mirrors pulsar_score::Engraving. */
export type Engraving = {
  width: number;
  height: number;
  /** SVG definitions the systems use. */
  glyphs: string;
  systems: System[];
  anchors: { beat: number; x: number; system: number }[];
};

/** A moment of the song, in seconds, and where it is. */
export type Moment = { time: number; x: number; system: number };

/** Every place on the page the song passes, in order. */
export function moments(song: Song, engraving: Engraving): Moment[] {
  return engraving.anchors.map((a) => ({ time: secondsAt(song, a.beat), x: a.x, system: a.system }));
}

/** Where the song is at `time`: gliding from each moment to the next. The end of one system and the start of
 *  the next are the same moment; from then on it's the next. */
export function place(all: Moment[], time: number): { x: number; system: number } {
  let low = 0;
  let high = all.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (all[middle].time <= time) low = middle + 1;
    else high = middle;
  }
  const from = all[Math.max(0, low - 1)];
  const to = all[low];
  if (!low || !to || to.system !== from.system || to.time <= from.time) return { x: from.x, system: from.system };
  return { x: from.x + ((time - from.time) / (to.time - from.time)) * (to.x - from.x), system: from.system };
}

/** The moment nearest to a place on a system. */
export function momentAt(all: Moment[], system: number, x: number): Moment | null {
  let best: Moment | null = null;
  all.forEach((m, i) => {
    // The bar line that ends a system is where the next one begins.
    if (m.system !== system || (all[i + 1] && all[i + 1].system !== system)) return;
    if (!best || Math.abs(m.x - x) < Math.abs(best.x - x)) best = m;
  });
  return best;
}

/** The stretch of the page that belongs to each system: up to halfway to its neighbours. */
export function bands(engraving: Engraving): { top: number; bottom: number }[] {
  const { systems, height } = engraving;
  const between = (i: number) => (systems[i].bottom + systems[i + 1].top) / 2;
  return systems.map((_, i) => ({
    top: i ? between(i - 1) : 0,
    bottom: i + 1 < systems.length ? between(i) : height,
  }));
}

/** How far down the page to be (page units) with the song at `x` on a system, showing `view` of it: the system
 *  at the top, and towards its end, as much of the next as fits, so you can read ahead. */
export function scrollFor(engraving: Engraving, at: { x: number; system: number }, view: number): number {
  const all = bands(engraving);
  const here = all[at.system];
  const next = all[at.system + 1];
  const { left, right } = engraving.systems[at.system];
  let top = here.top;
  if (next && next.bottom - view > top) {
    const t = Math.min(1, Math.max(0, ((at.x - left) / (right - left) - 0.55) / 0.4));
    top += (Math.min(next.top, next.bottom - view) - top) * t * t * (3 - 2 * t);
  }
  return Math.max(0, Math.min(top, engraving.height - view));
}
