import { describe, expect, it } from "vitest";
import { StripSteps } from "./controls";

describe("swiping a strip in steps", () => {
  it("creeps one at a time and leaps when swiped", () => {
    const strip = new StripSteps();
    // Putting a finger down moves nothing.
    expect(strip.move(60 / 127, 0)).toBe(0);
    expect(strip.move(61 / 127, 20)).toBe(1);
    expect(strip.move(60 / 127, 40)).toBe(-1);
    // Slow enough to look like a new touch, but right beside the last.
    expect(strip.move(61 / 127, 900)).toBe(1);
    expect(strip.move(71 / 127, 910)).toBeGreaterThan(30);
  });

  it("goes further when you lift and swipe again", () => {
    const strip = new StripSteps();
    strip.move(0.9, 0);
    expect(strip.move(0.1, 1000)).toBe(0);
    expect(strip.move(0.1 + 1 / 127, 1010)).toBe(1);
  });
});
