import { describe, expect, it } from "vitest";
import { bands, momentAt, moments, place, scrollFor, type Engraving } from "./sheetMusic";
import { blankSong } from "./songs";

// Two systems of one 4/4 bar: notes on beats 0, 2 and 4, a bar line at the end of each.
const page: Engraving = {
  width: 200,
  height: 100,
  glyphs: "",
  systems: [
    { top: 10, bottom: 30, left: 0, right: 100, music: "" },
    { top: 60, bottom: 80, left: 0, right: 100, music: "" },
  ],
  anchors: [
    { beat: 0, x: 20, system: 0 },
    { beat: 2, x: 60, system: 0 },
    { beat: 4, x: 100, system: 0 },
    { beat: 4, x: 10, system: 1 },
    { beat: 8, x: 100, system: 1 },
  ],
};
// One beat a second.
const song = { ...blankSong(), tempos: [{ beat: 0, bpm: 60 }] };
const all = moments(song, page);

describe("following sheet music", () => {
  it("glides between notes and jumps to the next system", () => {
    expect(place(all, -2)).toEqual({ x: 20, system: 0 });
    expect(place(all, 1)).toEqual({ x: 40, system: 0 });
    expect(place(all, 3)).toEqual({ x: 80, system: 0 });
    expect(place(all, 4)).toEqual({ x: 10, system: 1 });
    expect(place(all, 6)).toEqual({ x: 55, system: 1 });
    expect(place(all, 20)).toEqual({ x: 100, system: 1 });
  });

  it("finds the moment you point at", () => {
    expect(momentAt(all, 0, 55)?.time).toBe(2);
    // The end of a system isn't a moment of its own.
    expect(momentAt(all, 0, 99)?.time).toBe(2);
    expect(momentAt(all, 1, 0)?.time).toBe(4);
  });

  it("keeps the system in view, and the next one before it's needed", () => {
    expect(bands(page)).toEqual([
      { top: 0, bottom: 45 },
      { top: 45, bottom: 100 },
    ]);
    expect(scrollFor(page, { x: 20, system: 0 }, 60)).toBe(0);
    expect(scrollFor(page, { x: 100, system: 0 }, 60)).toBe(40);
    // It all fits: it stays put.
    expect(scrollFor(page, { x: 100, system: 1 }, 100)).toBe(0);
  });
});
