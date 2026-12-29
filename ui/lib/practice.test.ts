import { describe, expect, it } from "vitest";
import { Practice } from "./practice";
import type { Song } from "./songs";

/** At 60 bpm one beat is one second, so beats and seconds read the same. */
function song(notes: [key: number, start: number, length: number, track?: number][]): Song {
  return {
    version: 2,
    title: "t",
    artist: "",
    tempos: [{ beat: 0, bpm: 60 }],
    time_signatures: [{ beat: 0, numerator: 4, denominator: 4 }],
    tracks: [{ name: "Right hand" }, { name: "Left hand" }, { name: "Melody" }],
    notes: notes.map(([key, start, length, track = 0]) => ({ key, start, length, velocity: 90, track })),
  };
}

/** Plays `seconds` of real time in small frames, like the render loop does. */
function run(p: Practice, seconds: number) {
  for (let t = 0; t < seconds; t += 0.01) p.update(0.01);
}

describe("lead-in", () => {
  it("starts that many real seconds before the first note", () => {
    const p = new Practice(song([[60, 1, 1]]), 3);
    expect(p.time).toBe(-2);
    p.setLeadIn(1);
    expect(p.time).toBe(0);
  });

  it("stays in real seconds at slower speeds", () => {
    const p = new Practice(song([[60, 4, 1]]), 2);
    p.setSpeed(0.5);
    // 2 real seconds at half speed is 1 second of song.
    expect(p.time).toBe(3);
  });

  it("doesn't move a song that has already started", () => {
    const p = new Practice(song([[60, 1, 1]]), 1);
    p.playing = true;
    run(p, 0.5);
    const time = p.time;
    p.setLeadIn(5);
    expect(p.time).toBe(time);
  });
});

describe("playing", () => {
  it("ignores keys while paused", () => {
    const p = new Practice(song([[60, 0, 1]]), 0);
    p.press(60);
    p.press(61);
    expect([p.hits, p.wrong, p.playing]).toEqual([0, 0, false]);
  });

  it("waits at a chord until it is played", () => {
    const p = new Practice(song([[60, 1, 1], [64, 1, 1]]), 1);
    p.playing = true;
    run(p, 3);
    expect(p.time).toBe(1);
    p.press(60);
    p.press(64);
    expect(p.hits).toBe(2);
    run(p, 0.5);
    expect(p.time).toBeGreaterThan(1);
  });
});

describe("loop", () => {
  it("starts over at the end and keeps the last score", () => {
    const p = new Practice(song([[60, 0, 1]]), 1);
    p.loop = true;
    p.playing = true;
    run(p, 1);
    p.press(60);
    run(p, 2);
    expect(p.passes).toBe(1);
    expect(p.lastScore).toBe(100);
    expect(p.playing).toBe(true);
    expect(p.finished).toBe(false);
    expect(p.hits).toBe(0);
  });

  it("stops at the end when off", () => {
    const p = new Practice(song([[60, 0, 1]]), 0);
    p.mode = "tempo";
    p.playing = true;
    run(p, 3);
    expect([p.finished, p.playing, p.passes, p.lastScore]).toEqual([true, false, 1, 0]);
  });
});

describe("tracks", () => {
  it("plays every track until told otherwise", () => {
    const p = new Practice(song([[60, 0, 1], [48, 0, 1, 1], [72, 1, 1, 2]]));
    expect(p.tracks.map((t) => t.notes)).toEqual([1, 1, 1]);
    expect(p.total).toBe(3);
  });

  it("only scores and waits for the tracks you play", () => {
    const p = new Practice(song([[60, 0, 1], [48, 0, 1, 1], [72, 1, 1, 2]]), 0);
    p.setPlayed([1, 2]);
    expect(p.total).toBe(2);
    p.playing = true;
    run(p, 0.05);
    // Waiting on the left hand's C3 only; the right hand's C4 isn't yours.
    expect(p.waiting?.notes.filter((n) => p.isActive(n)).map((n) => n.key)).toEqual([48]);
    p.press(60);
    expect(p.wrong).toBe(1);
    p.press(48);
    expect(p.hits).toBe(1);
  });

  it("falls back to every track when the selection is empty or unknown", () => {
    const p = new Practice(song([[60, 0, 1], [48, 0, 1, 1]]));
    p.setPlayed([7]);
    expect([...p.played]).toEqual([0, 1, 2]);
  });
});

describe("Pulsar playing notes", () => {
  /** Records what Pulsar plays, as "key:velocity" (0 releases). Notes go in sorted by start, then key, like songs. */
  function recording(notes: [key: number, start: number, length: number, track?: number][]) {
    const p = new Practice(song(notes), 0);
    const played: string[] = [];
    p.sound = (key, velocity) => played.push(`${key}:${velocity}`);
    return { p, played };
  }

  it("plays every note in time when listening, and ignores your keys", () => {
    const { p, played } = recording([[60, 0, 1], [48, 1, 1, 1], [64, 1, 0.5]]);
    p.setMode("listen");
    p.playing = true;
    run(p, 0.5);
    expect(played).toEqual(["60:90"]);
    p.press(61);
    expect(p.wrong).toBe(0);
    run(p, 1.2);
    expect(played).toEqual(["60:90", "60:0", "48:90", "64:90", "64:0"]);
    run(p, 1);
    expect(played.at(-1)).toBe("48:0");
  });

  it("accompanies you on the tracks you don't play, waiting with you", () => {
    const { p, played } = recording([[36, 0, 0.5, 1], [48, 1, 1, 1], [60, 1, 1]]);
    p.setPlayed([0]);
    p.accompany = true;
    p.playing = true;
    run(p, 2);
    // The left hand's C2 played on its own; its C3 waits for your C4.
    expect(played).toEqual(["36:90", "36:0"]);
    expect(p.waiting?.start).toBe(1);
    p.press(60);
    run(p, 0.05);
    expect(played.at(-1)).toBe("48:90");
    expect(p.isAutoKey(48)).toBe(true);
  });

  it("lets go when paused or moved, and plays a repeated key again", () => {
    const { p, played } = recording([[60, 0, 1], [60, 1, 1]]);
    p.setMode("listen");
    p.playing = true;
    run(p, 1.5);
    expect(played).toEqual(["60:90", "60:0", "60:90"]);
    p.playing = false;
    expect(played.at(-1)).toBe("60:0");
    expect(p.isAutoKey(60)).toBe(false);
  });
});

describe("listening to some tracks", () => {
  it("plays and shows only the tracks you pick to hear", () => {
    const p = new Practice(song([[60, 0, 1], [48, 0, 1, 1]]), 0);
    const played: string[] = [];
    p.sound = (key, velocity) => played.push(`${key}:${velocity}`);
    p.setMode("listen");
    p.setHeard([1]);
    expect(p.notes.map((n) => p.isActive(n))).toEqual([false, true]);
    p.playing = true;
    run(p, 0.5);
    expect(played).toEqual(["48:90"]);
    // What you play when practicing is a separate choice.
    expect([...p.played]).toEqual([0, 1, 2]);
  });
});

describe("keys that may sound (wrong keys silent)", () => {
  it("lets any key sound unless a song is playing", () => {
    const p = new Practice(song([[60, 0, 1]]), 0);
    expect(p.soundKeys()).toBeNull();
    p.setMode("listen");
    p.playing = true;
    expect(p.soundKeys()).toBeNull();
  });

  it("waiting: the next two chords' notes still to play, on your tracks", () => {
    const p = new Practice(song([[60, 0, 1], [64, 0, 1], [48, 0, 1, 1], [62, 1, 1], [65, 2, 1]]), 0);
    p.setPlayed([0]);
    p.playing = true;
    expect(p.soundKeys()).toEqual([60, 62, 64]);
    p.press(60);
    expect(p.soundKeys()).toEqual([62, 64]);
    p.press(64);
    expect(p.soundKeys()).toEqual([62, 65]);
  });

  it("keeping tempo: notes around now and just ahead", () => {
    const p = new Practice(song([[60, 0, 1], [62, 0.4, 1], [64, 2, 1]]), 0);
    p.setMode("tempo");
    p.playing = true;
    expect(p.soundKeys()).toEqual([60, 62]);
    run(p, 1.7);
    expect(p.soundKeys()).toEqual([64]);
  });
});

describe("track sounds", () => {
  it("plays each of Pulsar's notes on its own track, and lets go of a key another track took over", () => {
    const p = new Practice(song([[60, 0, 2], [60, 1, 1, 1]]), 0);
    const sent: string[] = [];
    p.sound = (key, velocity, track) => sent.push(`${key}:${velocity}@${track}`);
    p.setMode("listen");
    p.playing = true;
    run(p, 1.5);
    expect(sent).toEqual(["60:90@0", "60:0@0", "60:90@1"]);
    p.playing = false;
    expect(sent.at(-1)).toBe("60:0@1");
  });

  it("knows which of your tracks each coming key belongs to", () => {
    const p = new Practice(song([[60, 0, 1], [48, 0, 1, 1], [62, 1, 1], [43, 1, 1, 2], [64, 9, 1]]), 0);
    p.setPlayed([0, 1]);
    expect([...p.keyTracks()]).toEqual([
      [60, 0],
      [48, 1],
      [62, 0],
      [64, 0],
    ]);
    p.playing = true;
    p.press(60);
    p.press(48);
    expect(p.keyTracks().has(60)).toBe(false);
    p.setMode("listen");
    expect(p.keyTracks().size).toBe(0);
  });
});

describe("fingering", () => {
  it("carries each note's finger into practice, and leaves unmarked notes without one", () => {
    const s = song([
      [69, 0, 1],
      [71, 1, 1],
    ]);
    s.notes[0].finger = 1;
    const p = new Practice(s, 0);
    expect(p.notes.map((n) => n.finger)).toEqual([1, undefined]);
  });
});

describe("setting the part on notes", () => {
  // A note a second, the third a chord with a long low note; the left hand plays once in between.
  const part = () => new Practice(song([[60, 0, 1], [62, 1, 0.5], [40, 2, 3], [64, 2, 1], [48, 2.5, 1, 1], [65, 3, 1], [67, 4, 1]]), 0);
  const inPart = (p: Practice) => p.notes.filter((n) => p.isActive(n)).map((n) => n.key);

  it("ends with the note you point at, and lets it ring", () => {
    const p = part();
    p.setPlayed([0]);
    p.endOn(1.1);
    expect(p.to).toBe(1.5);
    expect(inPart(p)).toEqual([60, 62]);
    // Up to the next note, even if this one is held longer.
    p.endOn(2.2);
    expect(p.to).toBe(3);
    expect(inPart(p)).toEqual([60, 62, 40, 64]);
    p.endOn(99);
    expect(p.hasSection).toBe(false);
  });

  it("moves the end note by note, from the start when there's none yet", () => {
    const p = part();
    p.setPlayed([0]);
    p.startOn(1);
    p.moveEnd(1);
    expect(inPart(p)).toEqual([62, 40, 64]);
    p.moveEnd(1);
    expect(inPart(p)).toEqual([62, 40, 64, 65]);
    p.moveEnd(-9);
    expect(inPart(p)).toEqual([62]);
    p.moveEnd(99);
    expect(p.to).toBe(p.duration);
    p.moveEnd(-1);
    expect(inPart(p)).toEqual([62, 40, 64, 65]);
  });

  it("frees the other end when one passes it", () => {
    const p = part();
    p.setPlayed([0]);
    p.endOn(1);
    p.startOn(3);
    expect(inPart(p)).toEqual([65, 67]);
    p.endOn(1);
    expect(inPart(p)).toEqual([60, 62]);
  });
});
