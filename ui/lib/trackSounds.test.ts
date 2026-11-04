import { describe, expect, it } from "vitest";
import { route } from "./trackSounds";

describe("routing your keyboard to track sounds", () => {
  it("sends everything to the first track you play when the keys all agree", () => {
    expect(route([0, 1], new Map([[60, 0]]), [2, 2])).toEqual({ rest: 2, keys: [] });
    expect(route([1], new Map(), [0, 3])).toEqual({ rest: 3, keys: [] });
  });

  it("sends each coming key to its own track's sound", () => {
    const keys = new Map([
      [64, 0],
      [40, 1],
      [43, 1],
    ]);
    expect(route([0, 1], keys, [2, 5])).toEqual({
      rest: 2,
      keys: [
        [40, 5],
        [43, 5],
      ],
    });
  });

  it("uses the app's sound for tracks without one", () => {
    expect(route([0, 1], new Map([[40, 1]]), [4])).toEqual({ rest: 4, keys: [[40, 0]] });
    expect(route([], new Map(), [])).toEqual({ rest: 0, keys: [] });
  });
});
