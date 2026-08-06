import { describe, expect, it } from "vitest";
import { deriveLiveCue, sanitizePetText, useReadyProviderOrLocal } from "./provider";
import { DEFAULT_SETTINGS } from "./types";

describe("streamed pet metadata sanitizing", () => {
  it("removes complete legacy expression tags", () => {
    expect(sanitizePetText("Mission complete. [pet: emotion=proud state=review look=90]")).toBe("Mission complete.");
  });

  it("hides a marker while it is split across stream chunks", () => {
    expect(sanitizePetText("Mission complete. [pe")).toBe("Mission complete.");
    expect(sanitizePetText("Mission complete. [pet: emotion=proud state=review]")).toBe("Mission complete.");
  });

  it("keeps ordinary bracketed prose", () => {
    expect(sanitizePetText("Use [draft] when the document is unfinished.")).toBe("Use [draft] when the document is unfinished.");
  });
});

describe("live Atlas cues", () => {
  it("looks toward a right-docked chat while thinking", () => {
    expect(deriveLiveCue("", "start", "right", "r1")).toMatchObject({
      expression: "thinking",
      state: "running",
      lookDirection: 90,
    });
  });

  it("reacts to success language without adding visible metadata", () => {
    expect(deriveLiveCue("The build is complete and ready.", "complete", "left", "r2")).toMatchObject({
      expression: "proud",
      state: "review",
      lookDirection: 270,
    });
  });

  it("uses a concerned failure cue for provider errors", () => {
    expect(deriveLiveCue("Connection failed", "error", "right", "r3")).toMatchObject({
      expression: "concerned",
      state: "failed",
    });
  });
});

describe("provider upgrade fallback", () => {
  it("moves a signed-out persisted provider to the ready local brain", () => {
    const previous = { ...DEFAULT_SETTINGS, provider: "openai-api" as const, model: "gpt-5.4-mini" };
    const next = useReadyProviderOrLocal(previous, [
      { id: "local-slm", state: "ready", available: true, authenticated: false, detail: "ready" },
      { id: "openai-api", state: "signedOut", available: true, authenticated: false, detail: "signed out" },
    ]);
    expect(next).toMatchObject({
      provider: "local-slm",
      model: "qwen2.5-coder-1.5b-instruct-q4_k_m",
      localBrainEnabled: true,
    });
  });

  it("preserves a ready persisted provider", () => {
    const previous = { ...DEFAULT_SETTINGS, provider: "codex-cli" as const };
    expect(useReadyProviderOrLocal(previous, [
      { id: "local-slm", state: "ready", available: true, authenticated: false, detail: "ready" },
      { id: "codex-cli", state: "ready", available: true, authenticated: true, detail: "ready" },
    ])).toBe(previous);
  });
});
