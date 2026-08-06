import { describe, expect, it } from "vitest";
import { STARTER_BITLINGS, defaultRegistry, draftFromPrompt } from "./bitlings";

describe("bundled Bitlings", () => {
  it("ships El Drago as the sixth companion with its Dragon Emperor atlas", () => {
    const elDrago = STARTER_BITLINGS.find((entry) => entry.manifest.id === "el-drago");
    expect(STARTER_BITLINGS.map((entry) => entry.manifest.id)).toEqual(["atlas", "miso", "byte", "orbit", "ember", "el-drago"]);
    expect(elDrago?.manifest.assets.signatureAtlas).toBe("/pets/el-drago/signature-atlas.webp");
    expect(elDrago?.manifest.signatureAction.label).toBe("Summon Dragon Emperor");
  });

  it("keeps Atlas selected and active by default", () => {
    expect(defaultRegistry()).toMatchObject({ selectedId: "atlas", activeId: "atlas" });
  });

  it("preserves explicit creator size, speed, and custom signature controls", () => {
    const draft = draftFromPrompt(
      "A compact owl. Set size to 0.84x, speed to 472, and its special move is Insight Glow.",
      "prompt-pictures",
    );
    expect(draft).toMatchObject({ size: 0.84, speed: 472, signatureKind: "custom", signatureLabel: "Insight Glow" });
  });

  it("normalizes percentages and clamps unsafe creator motion values", () => {
    const draft = draftFromPrompt("Size: 150%, movement speed: 999. Signature action: Prism Burst.", "prompt");
    expect(draft).toMatchObject({ size: 1.25, speed: 620, signatureKind: "custom", signatureLabel: "Prism Burst" });
  });

  it("uses stable descriptive presets when exact controls are omitted", () => {
    const draft = draftFromPrompt("A tiny rapid lantern creature", "prompt");
    expect(draft).toMatchObject({ size: 0.78, speed: 540 });
  });
});
