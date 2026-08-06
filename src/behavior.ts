import type { ActivityProfile } from "./types";

export type BehaviorPolicy = {
  roam: boolean;
  chase: boolean;
  proactiveSpeech: boolean;
  springs: boolean;
  largeTransforms: boolean;
  autonomousMinMs: number;
  autonomousMaxMs: number;
  chaseChance: number;
  speechChance: number;
};

const PROFILES: Record<ActivityProfile, BehaviorPolicy> = {
  "highly-active": { roam: true, chase: true, proactiveSpeech: true, springs: true, largeTransforms: true, autonomousMinMs: 3_400, autonomousMaxMs: 7_400, chaseChance: .58, speechChance: .32 },
  "playful-polite": { roam: true, chase: true, proactiveSpeech: true, springs: true, largeTransforms: true, autonomousMinMs: 8_000, autonomousMaxMs: 15_000, chaseChance: .22, speechChance: .12 },
  "calm-productivity": { roam: false, chase: false, proactiveSpeech: false, springs: false, largeTransforms: true, autonomousMinMs: 28_000, autonomousMaxMs: 42_000, chaseChance: 0, speechChance: 0 },
};

export function behaviorPolicy(profile: ActivityProfile, reducedMotion: boolean): BehaviorPolicy {
  const policy = PROFILES[profile];
  if (!reducedMotion) return policy;
  return { ...policy, roam: false, chase: false, springs: false, largeTransforms: false, chaseChance: 0 };
}

export function autonomousBehaviorAllowed(context: { typing: boolean; chatOpen: boolean; timerReaction: boolean; providerActive: boolean; dragging: boolean; switching: boolean; movementPaused: boolean }) {
  return !context.typing && !context.chatOpen && !context.timerReaction && !context.providerActive && !context.dragging && !context.switching && !context.movementPaused;
}

export function behaviorPriority(source: "autonomous" | "provider" | "timer" | "direct" | "switching") {
  return { autonomous: 15, provider: 75, timer: 80, direct: 90, switching: 100 }[source];
}
