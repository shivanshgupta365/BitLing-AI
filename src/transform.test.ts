import { describe, expect, it } from "vitest";
import { beginTransform, transformFrameAt } from "./transform";

describe("Atlas transformation sequencing", () => {
  it("plays robot to truck exactly once without wrapping", () => {
    const transition = beginTransform("robot", "right", "to-truck");
    expect(Array.from({ length: 8 }, (_, step) => transformFrameAt(transition, step)))
      .toEqual([0, 1, 2, 3, 4, 5, 6, 7]);
    expect(transformFrameAt(transition, 99)).toBe(7);
  });

  it("reverses the same strip for truck to robot", () => {
    const transition = beginTransform("truck", "left", "to-robot");
    expect(Array.from({ length: 8 }, (_, step) => transformFrameAt(transition, step)))
      .toEqual([7, 6, 5, 4, 3, 2, 1, 0]);
    expect(transition.facing).toBe("left");
  });
});
