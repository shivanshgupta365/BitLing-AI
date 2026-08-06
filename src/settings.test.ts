import { describe, expect, it } from "vitest";
import { DEFAULT_SETTINGS } from "./types";

describe("local brain settings", () => {
  it("selects the bundled local model for a new installation", () => {
    expect(DEFAULT_SETTINGS).toMatchObject({
      provider: "local-slm",
      model: "qwen2.5-coder-1.5b-instruct-q4_k_m",
      localBrainEnabled: true,
    });
  });

  it("preserves an existing provider when persisted settings are merged", () => {
    const persisted = {
      provider: "anthropic-api" as const,
      model: "claude-sonnet",
      secretName: "anthropic-api-key",
    };
    expect({ ...DEFAULT_SETTINGS, ...persisted }).toMatchObject(persisted);
  });
});
