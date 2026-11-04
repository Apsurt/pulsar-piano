// The sounds of the song on screen. Each track with its own sound gets an engine layer; notes Pulsar plays
// go to their track's layer, and your keyboard is routed key by key to the track each key belongs to.
import { engine } from "./engine";
import type { Track } from "./songs";

/** Changes go to the engine one after another, so a screen closing and the next one opening can't cross. */
let queue: Promise<unknown> = Promise.resolve();
const inTurn = <T>(job: () => Promise<T>): Promise<T> => {
  const next = queue.then(job, job);
  queue = next.catch(() => {});
  return next;
};

export class TrackSounds {
  /** Per track, its layer (0: the app's sound). */
  layers: number[] = [];
  private asked = 0;
  private route = "";

  /** Loads the tracks' sounds (only what changed); resolves with the ones that failed, and why. */
  async apply(tracks: Track[]): Promise<string[]> {
    const ask = ++this.asked;
    const sounds = tracks.map((t) => t.sound ?? null);
    const { layers, failed } = await inTurn(() => engine.setTrackSounds(sounds));
    if (ask === this.asked) this.layers = layers;
    return failed;
  }

  layer(track: number): number {
    return this.layers[track] ?? 0;
  }

  /** Routes your keyboard: the keys in `keyTracks` to their track's sound, the rest to the first track you play. */
  setRoute(played: number[], keyTracks: Map<number, number>) {
    const { rest, keys } = route(played, keyTracks, this.layers);
    const sent = `${rest}|${keys.join(";")}`;
    if (sent === this.route) return;
    this.route = sent;
    engine.setRoute(rest, keys).catch(() => {});
  }

  /** Leaving the song: back to the app's sound everywhere. */
  release() {
    this.asked++;
    this.layers = [];
    this.route = "";
    inTurn(() => engine.setRoute(0, [])).catch(() => {});
    inTurn(() => engine.setTrackSounds([])).catch(() => {});
  }
}

/** Where your keyboard goes: keys of coming notes to their track's layer, every other key to the layer of the
 *  first track you play. Only keys that differ from that are listed. */
export function route(
  played: number[],
  keyTracks: Map<number, number>,
  layers: number[],
): { rest: number; keys: [number, number][] } {
  const first = Math.min(...played);
  const rest = Number.isFinite(first) ? (layers[first] ?? 0) : 0;
  const keys: [number, number][] = [];
  for (const [key, track] of keyTracks) {
    const layer = layers[track] ?? 0;
    if (layer !== rest) keys.push([key, layer]);
  }
  keys.sort((a, b) => a[0] - b[0]);
  return { rest, keys };
}
