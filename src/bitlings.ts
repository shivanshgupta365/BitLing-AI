import type {
  ActivityProfile,
  BitlingDefinition,
  BitlingDraft,
  BitlingManifestV1,
  RegistrySnapshot,
  RuntimeSnapshot,
} from "./types";

export const ACTIVITY_PROFILES: { id: ActivityProfile; name: string; short: string; detail: string }[] = [
  { id: "playful-polite", name: "Playful but polite", short: "Lively, considerate", detail: "Regular roaming, gentle cursor curiosity, varied idle routines, and rare cooldown-controlled speech." },
  { id: "highly-active", name: "Highly active", short: "Maximum companion life", detail: "Frequent roaming, longer cursor chase bursts, faster reactions, and more proactive speech without focus stealing." },
  { id: "calm-productivity", name: "Calm productivity", short: "Quiet and focused", detail: "Sparse movement and subtle gaze, reacting mainly to timers, providers, results, and direct interaction." },
];

const now = "2026-07-15T00:00:00.000Z";
const standardAnimations: BitlingManifestV1["animations"] = {
  idle: { row: 0, frames: 6, frameMs: 125 },
  "running-right": { row: 1, frames: 8, frameMs: 84 },
  "running-left": { row: 2, frames: 8, frameMs: 84 },
  waving: { row: 3, frames: 4, frameMs: 135 },
  jumping: { row: 4, frames: 5, frameMs: 105 },
  failed: { row: 5, frames: 8, frameMs: 135 },
  waiting: { row: 6, frames: 6, frameMs: 145 },
  running: { row: 7, frames: 6, frameMs: 105 },
  review: { row: 8, frames: 6, frameMs: 125 },
  "look-a": { row: 9, frames: 8, frameMs: 125 },
  "look-b": { row: 10, frames: 8, frameMs: 125 },
};

function starter(
  id: string,
  name: string,
  role: string,
  traits: string[],
  greeting: string,
  palette: string[],
  signature: BitlingManifestV1["signatureAction"],
  accessibilityText: string,
  vehicleAtlas?: string,
  signatureAtlas?: string,
): BitlingDefinition {
  return {
    installed: true,
    valid: true,
    nickname: name,
    manifest: {
      manifestVersion: 1,
      id,
      name,
      role,
      origin: "bundled",
      renderer: "sprite-v2",
      assets: { spritesheet: `/pets/${id}/spritesheet.webp`, ...(vehicleAtlas ? { vehicleAtlas } : {}), ...(signatureAtlas ? { signatureAtlas } : {}) },
      hitbox: { x: 63, y: 128, width: 192, height: 208 },
      movement: { style: id === "orbit" ? "hover" : id === "ember" ? "glide" : "walk", speed: id === "byte" ? 430 : 360, scale: 1 },
      animations: standardAnimations,
      personality: { traits, greeting, palette },
      signatureAction: signature,
      accessibilityText,
      createdAt: now,
      updatedAt: now,
      sourceMode: "bundled",
      runtimeVersion: "1.0.0",
      spriteVersionNumber: 2,
    },
  };
}

export const STARTER_BITLINGS: BitlingDefinition[] = [
  starter("atlas", "Atlas", "Systems guardian", ["capable", "protective", "direct"], "Atlas online. What are we building?", ["#e64b3f", "#172c45", "#67e8f9"], { kind: "animation", label: "Transform" }, "A compact red and navy robotic guardian", "/pets/atlas/vehicle-atlas.webp"),
  starter("miso", "Miso", "Focus companion", ["gentle", "observant", "steady"], "I saved you a quiet place to focus.", ["#f7e3c3", "#e7a56f", "#24a7a0"], { kind: "timer", label: "Start focus curl", defaultMinutes: 25 }, "A compact cream and apricot cat with a centered teal charm"),
  starter("byte", "Byte", "Finder fox", ["agile", "resourceful", "bright"], "Point me at the thing you lost.", ["#b95834", "#17324d", "#55d9ee"], { kind: "launcher", label: "Find something" }, "A russet fox with navy and cyan finder accents"),
  starter("orbit", "Orbit", "Runtime drone", ["precise", "calm", "reliable"], "All systems visible. Nothing hidden.", ["#e8eceb", "#343b48", "#54dff4"], { kind: "status", label: "Show status ring" }, "A pearl and graphite drone with a physically attached cyan status ring"),
  starter("ember", "Ember", "Creative spark", ["warm", "curious", "encouraging"], "Let us make one small bright thing.", ["#d94c3f", "#633f75", "#e7b95b"], { kind: "prompt", label: "Spark a break", defaultMinutes: 5 }, "An ember red and amethyst dragon with a gold belly and attached tail spark"),
  starter("el-drago", "El Drago", "Dragon Emperor bey", ["fierce", "focused", "resolute"], "The Dragon Emperor is listening.", ["#d8dce0", "#102c55", "#e5263b"], { kind: "animation", label: "Summon Dragon Emperor" }, "A compact silver and violet battle top with a recessed navy face bolt and a flat red dragon crest", undefined, "/pets/el-drago/signature-atlas.webp"),
];

export function defaultRegistry(): RegistrySnapshot {
  return { bundled: STARTER_BITLINGS, user: [], selectedId: "atlas", activeId: "atlas" };
}

export function defaultRuntime(): RuntimeSnapshot {
  return {
    selectedId: "atlas",
    activeId: "atlas",
    activityProfile: "highly-active",
    soundEnabled: true,
    quietMode: false,
    reducedMotion: false,
    movementPaused: false,
    followForegroundDisplay: true,
    currentDisplay: "Current display",
    lastLocalStatus: "Atlas is active",
    switchInProgress: false,
  };
}

export function definitionFor(registry: RegistrySnapshot, id?: string) {
  return [...registry.bundled, ...registry.user].find((entry) => entry.manifest.id === id) ?? registry.bundled[0];
}

export function draftFromPrompt(prompt: string, sourceMode: BitlingDraft["sourceMode"]): BitlingDraft {
  const normalized = prompt.toLowerCase();
  const isFocus = /focus|study|calm|quiet/.test(normalized);
  const isFinder = /find|search|organize|file/.test(normalized);
  const isCreative = /creative|idea|draw|spark|write/.test(normalized);
  const isStatus = /status|system|monitor|runtime/.test(normalized);
  const role = isFocus ? "Focus companion" : isFinder ? "Finder companion" : isCreative ? "Creative companion" : isStatus ? "Status companion" : "Everyday companion";
  const explicitSize = prompt.match(/\b(?:size|scale)\s*(?:is|to|at|:|=)?\s*(\d+(?:\.\d+)?)\s*(x|%)?/i);
  const sizeValue = explicitSize
    ? Number(explicitSize[1]) / (explicitSize[2] === "%" || Number(explicitSize[1]) > 10 ? 100 : 1)
    : /\b(?:tiny|miniature)\b/.test(normalized) ? 0.78
      : /\b(?:small|compact)\b/.test(normalized) ? 0.9
        : /\b(?:large|big)\b/.test(normalized) ? 1.15
          : /\b(?:huge|giant)\b/.test(normalized) ? 1.25 : 1;
  const explicitSpeed = prompt.match(/\b(?:movement\s+)?speed\s*(?:is|to|at|:|=)?\s*(\d{2,3})\b/i);
  const speedValue = explicitSpeed
    ? Number(explicitSpeed[1])
    : /\b(?:very fast|rapid|speedy)\b/.test(normalized) ? 540
      : /\bfast\b/.test(normalized) ? 460
        : /\b(?:slow|gentle|calm)\b/.test(normalized) ? 240
          : isFocus ? 260 : 360;
  const signatureMatch = prompt.match(/\b(?:signature(?:\s+action)?|special(?:\s+(?:move|action))?)\s*(?:is|called|named|:|=)\s*["“]?([^.!?\n"”]{2,48})/i);
  const explicitSignature = signatureMatch?.[1].trim().replace(/\s+(?:and|with)\s+.*$/i, "");
  const signatureKind: BitlingDraft["signatureKind"] = explicitSignature ? "custom" : isFocus ? "timer" : isFinder ? "launcher" : isStatus ? "status" : isCreative ? "prompt" : "animation";
  return {
    name: "New Bitling",
    nickname: "Pip",
    role,
    personality: isFocus ? ["calm", "encouraging", "patient"] : ["curious", "warm", "resourceful"],
    palette: isCreative ? ["#e35d5b", "#6b4c9a", "#f5c86a"] : ["#dd7c58", "#263d54", "#5ed9d0"],
    size: Math.min(1.25, Math.max(0.72, Number.isFinite(sizeValue) ? sizeValue : 1)),
    movement: isStatus ? "hover" : "walk",
    speed: Math.min(620, Math.max(120, Number.isFinite(speedValue) ? speedValue : 360)),
    greeting: "I am here. What should we do together?",
    sound: true,
    reducedMotionBehavior: "Keep eye and head cues with gentle crossfades.",
    activityProfile: "highly-active",
    signatureKind,
    signatureLabel: explicitSignature ?? (isFocus ? "Start focus" : isFinder ? "Find something" : isStatus ? "Show status" : isCreative ? "Spark an idea" : "Celebrate"),
    sourceMode,
    prompt,
  };
}
