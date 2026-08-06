import { describe, expect, it } from "vitest";
import { autonomousBehaviorAllowed, behaviorPolicy, behaviorPriority } from "./behavior";

describe("activity profiles", () => {
  it("keeps all three profiles distinct and Highly Active the liveliest", () => {
    const high = behaviorPolicy("highly-active", false);
    const playful = behaviorPolicy("playful-polite", false);
    const calm = behaviorPolicy("calm-productivity", false);
    expect(high.autonomousMinMs).toBeLessThan(playful.autonomousMinMs);
    expect(high.chaseChance).toBeGreaterThan(playful.chaseChance);
    expect(calm.chase).toBe(false);
    expect(calm.proactiveSpeech).toBe(false);
  });

  it("lets Reduced Motion override roaming, chasing, springs, and transforms", () => {
    const reduced = behaviorPolicy("highly-active", true);
    expect(reduced).toMatchObject({ roam: false, chase: false, springs: false, largeTransforms: false, chaseChance: 0 });
  });

  it("yields autonomous behavior to every focus-sensitive activity", () => {
    const quiet = { typing: false, chatOpen: false, timerReaction: false, providerActive: false, dragging: false, switching: false, movementPaused: false };
    expect(autonomousBehaviorAllowed(quiet)).toBe(true);
    for (const key of Object.keys(quiet) as (keyof typeof quiet)[]) expect(autonomousBehaviorAllowed({ ...quiet, [key]: true })).toBe(false);
  });

  it("prioritizes direct and switching behavior over reactions and autonomy", () => {
    expect(behaviorPriority("switching")).toBeGreaterThan(behaviorPriority("direct"));
    expect(behaviorPriority("direct")).toBeGreaterThan(behaviorPriority("timer"));
    expect(behaviorPriority("timer")).toBeGreaterThan(behaviorPriority("provider"));
    expect(behaviorPriority("provider")).toBeGreaterThan(behaviorPriority("autonomous"));
  });
});
