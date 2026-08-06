import { describe, expect, it } from "vitest";
import { frameFor } from "./atlas";
import type { PetEvent } from "./types";

function cue(expression: PetEvent["expression"], lookDirection = 90): PetEvent {
  return { source: "ai", form: "robot", state: "running", expression, lookDirection };
}

describe("live expression animation mapping", () => {
  it("maps changing streamed sentiment to visible animation rows", () => {
    expect(frameFor(cue("thinking"), 1).row).toBe(7);
    expect(frameFor(cue("curious"), 1).row).toBe(6);
    expect(frameFor(cue("concerned"), 1).row).toBe(5);
    expect(frameFor(cue("excited"), 1).row).toBe(4);
  });

  it("periodically looks toward the docked chat while responding", () => {
    expect(frameFor(cue("thinking", 270), 3).row).toBe(10);
  });
});
