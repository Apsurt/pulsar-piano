import { describe, expect, it } from "vitest";
import { Practice, type Recording } from "./practice";
import { Replay } from "./replay";
import type { Song } from "./songs";

// A note a second, the third one a chord.
const song: Song = {
  version: 2,
  title: "t",
  artist: "",
  tempos: [{ beat: 0, bpm: 60 }],
  time_signatures: [{ beat: 0, numerator: 4, denominator: 4 }],
  tracks: [{ name: "Piano" }],
  notes: ([[60, 0], [62, 1], [64, 2], [67, 2], [65, 3]] as const).map(([key, start]) => ({
    key,
    start,
    length: 1,
    velocity: 90,
    track: 0,
  })),
};

/** Plays a script of [real seconds to let pass, key, down] and hands over the recording, and when each key
 *  really went down and up. */
function perform(script: [number, number, boolean][], mode: "wait" | "tempo" = "wait", speed = 1) {
  const p = new Practice(song, 0);
  const passes: Recording[] = [];
  p.onPass = (r) => passes.push(r);
  p.setMode(mode);
  p.speed = speed;
  p.restart();
  p.playing = true;
  const real: { key: number; start: number; end: number }[] = [];
  let now = 0;
  for (const [wait, key, down] of script) {
    for (let i = 0; i < Math.round(wait * 1000); i++) p.update(0.001);
    now += wait;
    if (down) {
      p.press(key);
      real.push({ key, start: now, end: NaN });
    } else {
      p.release(key);
      real.findLast((n) => n.key === key)!.end = now;
    }
  }
  p.stop();
  return { recording: passes[0], real };
}

/** What the replay sounds like: real seconds from its first press. */
function heard(r: Recording) {
  const notes = new Replay(r).played;
  return notes.map((n) => ({
    key: n.key,
    start: (n.start - notes[0].start) / r.speed,
    end: (n.end - notes[0].start) / r.speed,
  }));
}

function expectClose(a: { key: number; start: number; end: number }[], b: typeof a) {
  expect(a.map((n) => n.key)).toEqual(b.map((n) => n.key));
  a.forEach((n, i) => {
    expect(n.start).toBeCloseTo(b[i].start, 2);
    expect(n.end).toBeCloseTo(b[i].end, 2);
  });
}

const DOWN = true;
const UP = false;
/** Early, late by a little, a wrong key, a rolled chord, held too long and let go too soon. */
const uneven: [number, number, boolean][] = [
  [0, 60, DOWN],
  [0.85, 62, DOWN],
  [0.1, 60, UP],
  [1.12, 61, DOWN],
  [0.09, 61, UP],
  [0.2, 64, DOWN],
  [0.06, 67, DOWN],
  [0.4, 62, UP],
  [0.05, 64, UP],
  [0.93, 67, UP],
  [0.05, 65, DOWN],
  [0.2, 65, UP],
];

const slower: typeof uneven = [
  [0, 60, DOWN],
  [1.85, 62, DOWN],
  [0.1, 60, UP],
  [2.17, 61, DOWN],
  [0.09, 61, UP],
  [0.2, 64, DOWN],
  [0.06, 67, DOWN],
  [0.4, 62, UP],
  [0.05, 64, UP],
  [0.93, 67, UP],
  [0.65, 65, DOWN],
  [0.2, 65, UP],
];
/** The song doesn't wait here, so nothing can be far off. */
const steady: typeof uneven = [
  [0, 60, DOWN],
  [0.85, 62, DOWN],
  [0.1, 60, UP],
  [1.1, 64, DOWN],
  [0.06, 67, DOWN],
  [0.3, 62, UP],
  [0.05, 61, DOWN],
  [0.04, 61, UP],
  [0.3, 64, UP],
  [0.1, 67, UP],
  [0.18, 65, DOWN],
  [0.2, 65, UP],
];

describe("hearing a take as it sounded", () => {
  it.each([
    ["waiting", "wait", 1, uneven],
    ["waiting at half speed", "wait", 0.5, slower],
    ["keeping tempo", "tempo", 1, steady],
  ] as const)("keeps every small delay, early note and length: %s", (_, mode, speed, script) => {
    const { recording, real } = perform([...script], mode, speed);
    expectClose(heard(recording), real);
  });

  it("cuts a long pause to half a second, and nothing around it", () => {
    const { recording } = perform([
      [0, 60, DOWN],
      [0.9, 60, UP],
      [0.1 + 20, 62, DOWN],
      [0.9, 62, UP],
      [0.1 + 8, 64, DOWN],
      [0.07, 67, DOWN],
    ]);
    const [a, b, c, d] = heard(recording);
    expect(a.end).toBeCloseTo(0.9, 2);
    expect(b.start).toBeCloseTo(1.5, 2);
    expect(c.start - b.start).toBeCloseTo(1.5, 2);
    // The chord is still as rolled as it was.
    expect(d.start - c.start).toBeCloseTo(0.07, 2);
  });

  it("cuts a key held through a long pause along with it", () => {
    const { recording } = perform([
      [0, 60, DOWN],
      [5, 60, UP],
      [5, 62, DOWN],
    ]);
    const [a, b] = heard(recording);
    expect(a.end).toBeCloseTo(1.5, 2);
    expect(b.start).toBeCloseTo(1.5, 2);
  });

  it("puts the waits back into older takes", () => {
    const { recording } = perform([
      [0, 60, DOWN],
      [0.9, 60, UP],
      [0.3, 62, DOWN],
      [0.5, 62, UP],
    ]);
    for (const n of recording.played) delete n.startWait, delete n.endWait;
    const [a, b] = heard(recording);
    expect(a.end).toBeCloseTo(0.9, 2);
    expect(b.start).toBeCloseTo(1.2, 2);
    expect(b.end).toBeCloseTo(1.7, 2);
  });

  it("knows where the song is, standing still while it waited", () => {
    const { recording } = perform([
      [0, 60, DOWN],
      [1.3, 62, DOWN],
      [1.2, 64, DOWN],
      [0.1, 67, DOWN],
    ]);
    const replay = new Replay(recording);
    expect(replay.songTime(0.5)).toBeCloseTo(0.5);
    expect(replay.songTime(1.2)).toBeCloseTo(1);
    expect(replay.songTime(1.8)).toBeCloseTo(1.5, 2);
    for (const t of [-0.3, 0, 0.7, 1, 1.4, 2, 2.6]) expect(replay.songTime(replay.at(t))).toBeCloseTo(t);
    const alone = new Replay(null);
    expect([alone.at(1.7), alone.songTime(1.7)]).toEqual([1.7, 1.7]);
  });
});
