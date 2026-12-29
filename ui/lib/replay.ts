// A take's own clock, for hearing it as it really sounded. In wait mode the song stands still until you play,
// so on the song's clock every late note is on time; here those waits are put back, long ones cut short.
import type { Recording } from "./practice";

/** Real seconds: a longer silence while the song waits is cut to this. Still clearly a hesitation, without
 *  sitting through you answering the door. */
export const LONGEST_GAP = 0.5;

/** Somewhere the song stood still: where, for how long, and when in that time you pressed keys (real seconds). */
type Stop = { start: number; seconds: number; presses: number[] };

const same = (a: number, b: number) => Math.abs(a - b) < 1e-4;

/** Replay times are song seconds plus the waits so far (at the take's speed), so they play at that speed. */
export class Replay {
  private readonly stops: Stop[];
  private readonly speed: number;

  /** `null`: the song itself, which waits for nobody. */
  constructor(private readonly recording: Recording | null) {
    this.speed = recording?.speed ?? 1;
    this.stops = (recording?.waits ?? [])
      .map(({ start, seconds }) => ({
        start,
        seconds,
        presses: recording!.played
          .filter((n) => same(n.start, start) && n.startWait !== undefined)
          .map((n) => n.startWait!)
          .sort((a, b) => a - b),
      }))
      .sort((a, b) => a.start - b.start);
  }

  /** The replay time `waited` real seconds into the stop at a song time, or when the song got there. */
  at(time: number, waited = 0): number {
    let extra = 0;
    for (const stop of this.stops) {
      if (same(stop.start, time)) extra += cut(stop, waited);
      else if (stop.start < time) extra += cut(stop, stop.seconds);
      else break;
    }
    return time + extra * this.speed;
  }

  /** Where the song is at a replay time. */
  songTime(at: number): number {
    let extra = 0;
    for (const stop of this.stops) {
      if (at <= stop.start + extra) break;
      const length = cut(stop, stop.seconds) * this.speed;
      if (at < stop.start + extra + length) return stop.start;
      extra += length;
    }
    return at - extra;
  }

  /** What you played, in replay times. An older take only knows how long the song waited, which is when the
   *  last key it waited for went down: everything at that stop goes there. */
  get played(): { key: number; velocity: number; start: number; end: number }[] {
    return (this.recording?.played ?? []).map(({ key, velocity, start, end, startWait, endWait }) => ({
      key,
      velocity,
      start: this.at(start, startWait ?? Infinity),
      end: this.at(end, endWait ?? Infinity),
    }));
  }
}

/** Real seconds into a stop, with each silence between presses cut to the longest gap. */
function cut(stop: Stop, waited: number): number {
  const until = Math.min(waited, stop.seconds);
  let kept = 0;
  let last = 0;
  for (const press of stop.presses) {
    if (press > until) break;
    kept += Math.min(press - last, LONGEST_GAP);
    last = press;
  }
  return kept + Math.min(until - last, LONGEST_GAP);
}
