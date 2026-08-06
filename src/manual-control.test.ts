import { describe, expect, it } from "vitest";
import { manualControlKey } from "./manual-control";

describe("focused manual controls", () => {
  it("accepts unmodified W/A/S/D without caring about case", () => {
    expect(manualControlKey({ key: "W" })).toBe("w");
    expect(manualControlKey({ key: "a" })).toBe("a");
    expect(manualControlKey({ key: "S" })).toBe("s");
    expect(manualControlKey({ key: "d" })).toBe("d");
  });

  it("rejects repeats, modifiers, editable targets, and unrelated keys", () => {
    expect(manualControlKey({ key: "w", repeat: true })).toBeUndefined();
    expect(manualControlKey({ key: "a", metaKey: true })).toBeUndefined();
    expect(manualControlKey({ key: "s", editable: true })).toBeUndefined();
    expect(manualControlKey({ key: "ArrowUp" })).toBeUndefined();
  });
});
