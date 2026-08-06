import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { defaultRegistry, defaultRuntime } from "./bitlings";
import type { ActivityProfile, BitlingDefinition, BitlingDraft, RegistrySnapshot, RuntimeSnapshot, SignatureActionResult, SwitchTicket } from "./types";

const REGISTRY_KEY = "bitling-browser-registry-v1";
const RUNTIME_KEY = "bitling-browser-runtime-v1";

function readStored<T>(key: string, fallback: T): T {
  try { return { ...fallback, ...JSON.parse(localStorage.getItem(key) ?? "{}") }; }
  catch { return fallback; }
}

let browserRegistry = typeof localStorage === "undefined" ? defaultRegistry() : readStored(REGISTRY_KEY, defaultRegistry());
let browserRuntime = typeof localStorage === "undefined" ? defaultRuntime() : readStored(RUNTIME_KEY, defaultRuntime());
const browserEvents = new EventTarget();

function persistBrowser() {
  localStorage.setItem(REGISTRY_KEY, JSON.stringify(browserRegistry));
  localStorage.setItem(RUNTIME_KEY, JSON.stringify(browserRuntime));
  browserEvents.dispatchEvent(new CustomEvent("registry", { detail: browserRegistry }));
  browserEvents.dispatchEvent(new CustomEvent("runtime", { detail: browserRuntime }));
}

async function nativeOr<T>(command: string, args: Record<string, unknown> | undefined, fallback: () => T | Promise<T>): Promise<T> {
  try { return await invoke<T>(command, args); }
  catch { return await fallback(); }
}

export async function loadRegistry() {
  const registry = await nativeOr<RegistrySnapshot>("registry_snapshot", undefined, () => browserRegistry);
  browserRegistry = registry;
  return registry;
}

export async function loadRuntime() {
  const runtime = await nativeOr<RuntimeSnapshot>("runtime_snapshot", undefined, () => browserRuntime);
  browserRuntime = runtime;
  return runtime;
}

export async function loadBitlingState() {
  const [registry, runtime] = await Promise.all([loadRegistry(), loadRuntime()]);
  return { registry, runtime };
}

export async function selectBitling(id: string) {
  return nativeOr<RegistrySnapshot>("select_bitling", { id }, () => {
    browserRegistry = { ...browserRegistry, selectedId: id };
    browserRuntime = { ...browserRuntime, selectedId: id, lastLocalStatus: `${id} selected` };
    persistBrowser();
    return browserRegistry;
  });
}

function browserSwitch(id: string): SwitchTicket {
  const ticket: SwitchTicket = { id: crypto.randomUUID(), fromId: browserRuntime.activeId, toId: id, status: "committed", createdAt: new Date().toISOString() };
  browserRegistry = { ...browserRegistry, selectedId: id, activeId: id };
  browserRuntime = { ...browserRuntime, selectedId: id, activeId: id, movementPaused: false, lastLocalStatus: `${id} is active` };
  persistBrowser();
  return ticket;
}

export async function switchBitling(id: string) { return nativeOr<SwitchTicket>("switch_bitling", { id }, () => browserSwitch(id)); }
export async function launchSelectedBitling() { return nativeOr<SwitchTicket>("launch_selected_bitling", undefined, () => browserSwitch(browserRegistry.selectedId)); }
export async function deactivateBitling() {
  return nativeOr<RuntimeSnapshot>("deactivate_bitling", undefined, () => {
    browserRegistry = { ...browserRegistry, activeId: undefined };
    browserRuntime = { ...browserRuntime, activeId: undefined, lastLocalStatus: "Companion deactivated" };
    persistBrowser();
    return browserRuntime;
  });
}

export async function setActivityProfile(profile: ActivityProfile) {
  return nativeOr<RuntimeSnapshot>("set_activity_profile", { profile }, () => {
    browserRuntime = { ...browserRuntime, activityProfile: profile, lastLocalStatus: "Energy mode updated" };
    persistBrowser();
    return browserRuntime;
  });
}

export async function updateRuntimePreferences(preferences: Partial<Pick<RuntimeSnapshot, "soundEnabled" | "quietMode" | "reducedMotion" | "followForegroundDisplay">>) {
  return nativeOr<RuntimeSnapshot>("update_runtime_preferences", { preferences }, () => {
    browserRuntime = { ...browserRuntime, ...preferences, lastLocalStatus: "Settings saved locally" };
    persistBrowser();
    return browserRuntime;
  });
}

export async function setMovementPaused(paused: boolean) {
  return nativeOr<RuntimeSnapshot>("set_runtime_movement_paused", { paused }, () => {
    browserRuntime = { ...browserRuntime, movementPaused: paused, lastLocalStatus: paused ? "Movement paused" : "Movement resumed" };
    persistBrowser();
    return browserRuntime;
  });
}

export async function toggleMovementPaused() {
  return nativeOr<RuntimeSnapshot>("toggle_runtime_movement_paused", undefined, () => {
    browserRuntime = { ...browserRuntime, movementPaused: !browserRuntime.movementPaused, lastLocalStatus: browserRuntime.movementPaused ? "Movement resumed" : "Movement paused" };
    persistBrowser();
    return browserRuntime;
  });
}

export async function updateNickname(id: string, nickname: string) {
  return nativeOr<RegistrySnapshot>("update_bitling_nickname", { id, nickname }, () => {
    const update = (entry: BitlingDefinition) => entry.manifest.id === id ? { ...entry, nickname } : entry;
    browserRegistry = { ...browserRegistry, bundled: browserRegistry.bundled.map(update), user: browserRegistry.user.map(update) };
    persistBrowser();
    return browserRegistry;
  });
}

export async function installBitling(draft: BitlingDraft, createAndLaunch: boolean) {
  return nativeOr<BitlingDefinition>("install_bitling", { draft, createAndLaunch }, () => {
    const idBase = draft.name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "bitling";
    let id = idBase;
    let suffix = 2;
    const used = new Set([...browserRegistry.bundled, ...browserRegistry.user].map((entry) => entry.manifest.id));
    while (used.has(id)) id = `${idBase}-${suffix++}`;
    const now = new Date().toISOString();
    const definition: BitlingDefinition = {
      nickname: draft.nickname,
      installed: true,
      valid: true,
      manifest: {
        manifestVersion: 1, id, name: draft.name, role: draft.role, origin: "user",
        renderer: draft.sanitizedImage ? "image-cutout-v1" : "procedural-svg-v1",
        assets: draft.sanitizedImage ? { portrait: draft.sanitizedImage } : {},
        hitbox: { x: 63, y: 128, width: 192, height: 208 },
        movement: { style: draft.movement, speed: draft.speed, scale: draft.size },
        animations: {}, personality: { traits: draft.personality, greeting: draft.greeting, palette: draft.palette },
        signatureAction: { kind: draft.signatureKind, label: draft.signatureLabel },
        accessibilityText: `${draft.name}, ${draft.role}`, createdAt: now, updatedAt: now,
        sourceMode: draft.sourceMode, runtimeVersion: "1.0.0",
      },
    };
    browserRegistry = { ...browserRegistry, user: [...browserRegistry.user, definition], selectedId: id };
    browserRuntime = { ...browserRuntime, selectedId: id };
    if (createAndLaunch) browserSwitch(id); else persistBrowser();
    return definition;
  });
}

export async function duplicateBitling(id: string) { return nativeOr<BitlingDefinition>("duplicate_bitling", { id }, async () => {
  const source = browserRegistry.user.find((entry) => entry.manifest.id === id);
  if (!source) throw new Error("Only My Bitlings can be duplicated");
  return installBitling({
    name: `${source.manifest.name} Copy`, nickname: `${source.nickname} Copy`, role: source.manifest.role,
    personality: source.manifest.personality.traits, palette: source.manifest.personality.palette,
    size: source.manifest.movement.scale, movement: source.manifest.movement.style, speed: source.manifest.movement.speed,
    greeting: source.manifest.personality.greeting, sound: true, reducedMotionBehavior: "Keep subtle cues.", activityProfile: browserRuntime.activityProfile,
    signatureKind: source.manifest.signatureAction.kind, signatureLabel: source.manifest.signatureAction.label,
    sourceMode: source.manifest.sourceMode === "bundled" ? "prompt" : source.manifest.sourceMode, prompt: "",
    sanitizedImage: source.manifest.renderer === "image-cutout-v1" ? source.manifest.assets.portrait : undefined,
  }, false);
}); }

export async function deleteBitling(id: string) { return nativeOr<RegistrySnapshot>("delete_bitling", { id }, () => {
  if (browserRegistry.activeId === id) throw new Error("Deactivate this Bitling before deleting it");
  browserRegistry = { ...browserRegistry, user: browserRegistry.user.filter((entry) => entry.manifest.id !== id), selectedId: browserRegistry.selectedId === id ? "atlas" : browserRegistry.selectedId };
  browserRuntime = { ...browserRuntime, selectedId: browserRegistry.selectedId };
  persistBrowser();
  return browserRegistry;
}); }

export async function runSignatureAction(minutes?: number) { return nativeOr<SignatureActionResult>("run_signature_action", { minutes }, () => {
  const bitlingId = browserRuntime.activeId ?? browserRuntime.selectedId;
  const definition = [...browserRegistry.bundled, ...browserRegistry.user].find((entry) => entry.manifest.id === bitlingId);
  const kind = definition?.manifest.signatureAction.kind ?? "animation";
  const label = definition?.manifest.signatureAction.label ?? "Signature action";
  return {
    bitlingId,
    kind,
    message: `${definition?.nickname ?? "Bitling"} used ${label}`,
    animationState: kind === "custom" ? "custom-special" : "waving",
    durationMs: kind === "custom" ? 1_800 : 1_600,
  };
}); }
export async function openPlatform(destination = "home") { return nativeOr<void>("open_bitling_platform", { destination }, () => undefined); }
export async function shutdownApp() { return nativeOr<void>("shutdown_app", undefined, () => undefined); }

export async function listenSafely<T>(event: string, handler: (payload: T) => void): Promise<() => void> {
  try { return await listen<T>(event, (message) => handler(message.payload)); }
  catch { return () => undefined; }
}

export async function emitSafely<T>(event: string, payload?: T): Promise<void> {
  try { await emit(event, payload); }
  catch { /* Browser preview has no native event bus. */ }
}

export function bitlingAssetUrl(value?: string) {
  if (!value) return "";
  if (value.startsWith("data:") || value.startsWith("http") || value.startsWith("asset:")) return value;
  if (value.startsWith("/")) {
    if (value.startsWith("/pets/")) return value;
    try { return convertFileSrc(value); } catch { return value; }
  }
  if (value.startsWith("pets/")) return `/${value}`;
  try { return convertFileSrc(value); } catch { return value; }
}

export function subscribeBitlingState(callbacks: { registry?: (value: RegistrySnapshot) => void; runtime?: (value: RuntimeSnapshot) => void }) {
  const disposers: (() => void)[] = [];
  const registryBrowser = (event: Event) => callbacks.registry?.((event as CustomEvent<RegistrySnapshot>).detail);
  const runtimeBrowser = (event: Event) => callbacks.runtime?.((event as CustomEvent<RuntimeSnapshot>).detail);
  browserEvents.addEventListener("registry", registryBrowser);
  browserEvents.addEventListener("runtime", runtimeBrowser);
  disposers.push(() => browserEvents.removeEventListener("registry", registryBrowser), () => browserEvents.removeEventListener("runtime", runtimeBrowser));
  void listenSafely<RegistrySnapshot>("bitling://registry", (payload) => callbacks.registry?.(payload)).then((dispose) => disposers.push(dispose));
  void listenSafely<RuntimeSnapshot>("bitling://runtime", (payload) => callbacks.runtime?.(payload)).then((dispose) => disposers.push(dispose));
  return () => disposers.splice(0).forEach((dispose) => dispose());
}
