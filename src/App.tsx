import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import { CELL_HEIGHT, CELL_WIDTH, frameFor, formMotionState } from "./atlas";
import { behaviorPolicy } from "./behavior";
import { definitionFor } from "./bitlings";
import { PET_MULTI_CLICK_WINDOW_MS } from "./gesture";
import { manualControlKey } from "./manual-control";
import { bitlingAssetUrl, listenSafely, loadBitlingState, openPlatform, runSignatureAction, subscribeBitlingState, toggleMovementPaused } from "./runtime";
import { beginTransform, idleTransform, TRANSFORM_FRAME_COUNT, TRANSFORM_FRAME_MS, transformFrameAt } from "./transform";
import type {
  ActivityProfile,
  BitlingDefinition,
  ChatDockSnapshot,
  FacingDirection,
  LivePetCue,
  MotionSnapshot,
  PetCommand,
  PetEvent,
  PetForm,
  RegistrySnapshot,
  RuntimeSnapshot,
  SignatureActionEvent,
  TransformSnapshot,
} from "./types";

const initialEvent: PetEvent = { source: "random", state: "idle", expression: "neutral", form: "robot", priority: 1, interruptible: true };

const AUTONOMOUS_STATES: PetEvent["state"][] = ["waving", "jumping", "waiting", "review", "idle"];
const PROACTIVE_LINES: Record<string, string[]> = {
  atlas: ["Systems look steady.", "Ready when you are.", "I have the perimeter."],
  miso: ["Tiny pause? Then one good thing.", "I saved your place.", "Slow breath. Soft focus."],
  byte: ["Need me to find something?", "I spotted a loose thread.", "Quick paws, clear path."],
  orbit: ["Runtime is calm.", "Status ring is clear.", "All signals accounted for."],
  ember: ["A small spark is enough.", "Stretch your wings.", "Want a strange little idea?"],
  "el-drago": ["The Dragon Emperor watches.", "Hold your line.", "Power needs focus."],
};

function greeting(definition?: BitlingDefinition) {
  if (!definition) return "Bitling AI is ready.";
  return definition.manifest.personality.greeting || `${definition.nickname} is ready.`;
}

function toneFor(id: string, kind: "pat" | "land" | "success") {
  const roots: Record<string, number> = { atlas: 124, miso: 294, byte: 220, orbit: 392, ember: 165, "el-drago": 72 };
  const root = roots[id] ?? 260;
  return kind === "pat" ? [root, root * 1.25] : kind === "land" ? [root * .78, root] : [root, root * 1.5, root * 2];
}

export default function PetSurface() {
  const [registry, setRegistry] = useState<RegistrySnapshot>();
  const [runtime, setRuntime] = useState<RuntimeSnapshot>();
  const [petEvent, setPetEvent] = useState<PetEvent>(initialEvent);
  const [frameTick, setFrameTick] = useState(0);
  const [controlsOpen, setControlsOpen] = useState(false);
  const [movementUnlocked, setMovementUnlocked] = useState(false);
  const [chatOpen, setChatOpen] = useState(false);
  const [speech, setSpeech] = useState<string>();
  const [aiActive, setAiActive] = useState(false);
  const [hovering, setHovering] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [motion, setMotion] = useState<MotionSnapshot>({ x: 0, y: 0, velocityX: 0, velocityY: 0, heading: 0, unlocked: false, active: true, form: "robot", monitor: "", phase: "idle", boundaryHitCount: 0, boundaryStalled: false });
  const [transformSnapshot, setTransformSnapshot] = useState<TransformSnapshot>(() => idleTransform("robot", "right"));
  const [spiritSummon, setSpiritSummon] = useState<{ frame: number; reduced: boolean }>();
  const [customSpecial, setCustomSpecial] = useState<{ label: string; reduced: boolean }>();
  const clickCount = useRef(0);
  const clickTimer = useRef<number | undefined>(undefined);
  const controlsTimer = useRef<number | undefined>(undefined);
  const speechTimer = useRef<number | undefined>(undefined);
  const cueTimer = useRef<number | undefined>(undefined);
  const hoverTimer = useRef<number | undefined>(undefined);
  const autonomousTimer = useRef<number | undefined>(undefined);
  const transformTimer = useRef<number | undefined>(undefined);
  const spiritFrameTimer = useRef<number | undefined>(undefined);
  const spiritEndTimer = useRef<number | undefined>(undefined);
  const customSpecialEndTimer = useRef<number | undefined>(undefined);
  const manualKeys = useRef(new Set<string>());
  const lastPointer = useRef({ screenX: 0, screenY: 0, localX: 96, localY: 104, at: 0 });
  const dragSession = useRef<{ pointerId: number; startX: number; startY: number; grabX: number; grabY: number; active: boolean } | undefined>(undefined);
  const suppressClick = useRef(false);
  const priority = useRef(0);
  const priorityTimer = useRef<number | undefined>(undefined);
  const facing = useRef<FacingDirection>("right");
  const transforming = useRef(false);
  const boundaryPauseAnnounced = useRef(false);
  const rotorRef = useRef<HTMLDivElement | null>(null);
  const audio = useRef<AudioContext | undefined>(undefined);

  const activeDefinition = useMemo(() => registry ? definitionFor(registry, runtime?.activeId) : undefined, [registry, runtime?.activeId]);
  const active = Boolean(runtime?.activeId);
  const profile = runtime?.activityProfile ?? "highly-active";
  const reducedMotion = runtime?.reducedMotion ?? false;

  const showSpeech = useCallback((text: string, duration = 3600) => {
    if (!text || runtime?.quietMode) return;
    window.clearTimeout(speechTimer.current);
    setSpeech(text);
    speechTimer.current = window.setTimeout(() => setSpeech(undefined), duration);
  }, [runtime?.quietMode]);

  const playCue = useCallback((kind: "pat" | "land" | "success") => {
    if (!runtime?.soundEnabled || runtime.quietMode) return;
    try {
      const context = audio.current ?? new AudioContext(); audio.current = context;
      const notes = toneFor(activeDefinition?.manifest.id ?? "custom", kind);
      notes.forEach((frequency, index) => {
        const oscillator = context.createOscillator(); const gain = context.createGain();
        oscillator.type = activeDefinition?.manifest.id === "orbit" ? "sine" : activeDefinition?.manifest.id === "byte" ? "triangle" : "square";
        oscillator.frequency.value = frequency; gain.gain.setValueAtTime(.0001, context.currentTime + index * .055); gain.gain.exponentialRampToValueAtTime(.035, context.currentTime + index * .055 + .012); gain.gain.exponentialRampToValueAtTime(.0001, context.currentTime + index * .055 + .09);
        oscillator.connect(gain).connect(context.destination); oscillator.start(context.currentTime + index * .055); oscillator.stop(context.currentTime + index * .055 + .1);
      });
    } catch { /* sound stays optional */ }
  }, [activeDefinition?.manifest.id, runtime?.quietMode, runtime?.soundEnabled]);

  const scheduleEvent = useCallback((event: PetEvent, eventPriority: number, duration = 1800) => {
    if (eventPriority < priority.current || transforming.current) return false;
    window.clearTimeout(priorityTimer.current);
    priority.current = eventPriority;
    setPetEvent(event);
    priorityTimer.current = window.setTimeout(() => {
      priority.current = 0;
      setPetEvent((current) => ({ ...current, source: "random", state: "idle", expression: "neutral", lookDirection: current.lookDirection, priority: 1 }));
    }, reducedMotion ? Math.min(duration, 900) : duration);
    return true;
  }, [reducedMotion]);

  const revealControls = useCallback(() => {
    window.clearTimeout(controlsTimer.current); setControlsOpen(true);
    controlsTimer.current = window.setTimeout(() => setControlsOpen(false), 8_500);
  }, []);

  const toggleChat = useCallback(async () => {
    const visible = !chatOpen;
    try { const snapshot = await invoke<ChatDockSnapshot>("set_chat_visible", { visible, focus: visible }); setChatOpen(snapshot.visible); }
    catch { setChatOpen(visible); }
  }, [chatOpen]);

  const toggleMovement = useCallback(async () => {
    let unlocked = !movementUnlocked;
    try { const snapshot = await invoke<MotionSnapshot>("toggle_movement_lock"); unlocked = snapshot.unlocked; setMotion(snapshot); }
    catch { /* preview */ }
    setMovementUnlocked(unlocked);
    if (unlocked) {
      await invoke("focus_pet_window").catch(() => undefined);
      showSpeech(runtime?.movementPaused ? "Controls unlocked. Movement is paused." : "Controls unlocked. Use W/A/S/D.", 2100);
    } else showSpeech("Movement controls locked.", 1700);
  }, [movementUnlocked, runtime?.movementPaused, showSpeech]);

  const transform = useCallback(async () => {
    if (activeDefinition?.manifest.id !== "atlas" || transforming.current || reducedMotion) {
      if (activeDefinition?.manifest.id === "atlas" && reducedMotion) showSpeech("Large transforms are off while Reduced Motion is on.", 2400);
      return;
    }
    transforming.current = true; priority.current = 100;
    const transition = beginTransform(petEvent.form, facing.current);
    const nextForm = transition.to;
    setTransformSnapshot(transition);
    setPetEvent((current) => ({ ...current, state: "transforming", source: "user", durationMs: 900, priority: 100 }));
    showSpeech(nextForm === "truck" ? "Transformation engaged." : "Returning to robot form.", 1800);
    let step = 0; window.clearInterval(transformTimer.current);
    transformTimer.current = window.setInterval(() => {
      step += 1;
      if (step < TRANSFORM_FRAME_COUNT) { setTransformSnapshot((current) => ({ ...current, frame: transformFrameAt(current, step) })); return; }
      window.clearInterval(transformTimer.current); transformTimer.current = undefined;
      setPetEvent((current) => ({ ...current, form: nextForm, state: "idle", expression: "proud", source: "user" }));
      setTransformSnapshot(idleTransform(nextForm, facing.current)); transforming.current = false; priority.current = 0; playCue("success");
    }, TRANSFORM_FRAME_MS);
  }, [activeDefinition?.manifest.id, petEvent.form, playCue, reducedMotion, showSpeech]);

  const summonDragonEmperor = useCallback(() => {
    window.clearInterval(spiritFrameTimer.current);
    window.clearTimeout(spiritEndTimer.current);
    priority.current = 100;
    const reduced = reducedMotion;
    setSpiritSummon({ frame: reduced ? 7 : 0, reduced });
    setPetEvent((current) => ({ ...current, source: "user", state: "idle", expression: "proud", form: "robot", priority: 100 }));
    showSpeech(reduced ? "Dragon Emperor crest revealed." : "Dragon Emperor, awaken.", reduced ? 1500 : 2200);
    if (!reduced) {
      let frame = 0;
      spiritFrameTimer.current = window.setInterval(() => {
        frame = Math.min(frame + 1, 7);
        setSpiritSummon({ frame, reduced: false });
      }, 120);
    }
    spiritEndTimer.current = window.setTimeout(() => {
      window.clearInterval(spiritFrameTimer.current);
      spiritFrameTimer.current = undefined;
      setSpiritSummon(undefined);
      priority.current = 0;
      setPetEvent((current) => ({ ...current, source: "random", state: "idle", expression: "neutral", form: "robot", priority: 1 }));
    }, reduced ? 650 : 1180);
  }, [reducedMotion, showSpeech]);

  const revealCustomSpecial = useCallback(() => {
    const label = activeDefinition?.manifest.signatureAction.label || "Custom special";
    const duration = reducedMotion ? 900 : 1_800;
    window.clearTimeout(customSpecialEndTimer.current);
    setCustomSpecial({ label, reduced: reducedMotion });
    scheduleEvent({ ...initialEvent, source: "user", state: reducedMotion ? "review" : "jumping", expression: "proud", form: petEvent.form, priority: 96 }, 96, duration);
    showSpeech(label, duration);
    customSpecialEndTimer.current = window.setTimeout(() => setCustomSpecial(undefined), duration);
  }, [activeDefinition?.manifest.signatureAction.label, petEvent.form, reducedMotion, scheduleEvent, showSpeech]);

  const signature = useCallback(async () => {
    try { await runSignatureAction(); }
    catch (error) { showSpeech(String(error), 3000); }
  }, [showSpeech]);

  const releaseManualKeys = useCallback((announce = false) => {
    if (!manualKeys.current.size) return;
    manualKeys.current.clear();
    void invoke<MotionSnapshot>("release_manual_motion").then(setMotion).catch(() => undefined);
    if (announce) showSpeech("Controls released.", 1300);
  }, [showSpeech]);

  const handleCommand = useCallback((command: PetCommand) => {
    if (command === "toggle-controls") { controlsOpen ? setControlsOpen(false) : revealControls(); return; }
    if (command === "toggle-chat") { void toggleChat(); return; }
    if (command === "transform" || command === "signature-action") { void signature(); return; }
    if (command === "toggle-movement-paused") { void toggleMovementPaused().then(setRuntime); return; }
    if (command === "show-settings") { void openPlatform("settings"); return; }
    if (command === "escape") { setControlsOpen(false); setChatOpen(false); void invoke("set_chat_visible", { visible: false, focus: false }).catch(() => undefined); }
  }, [controlsOpen, revealControls, signature, toggleChat]);

  const applyLiveCue = useCallback((cue: LivePetCue) => {
    if (transforming.current) return;
    window.clearTimeout(cueTimer.current); setAiActive(true); priority.current = 75;
    setPetEvent((current) => ({ ...current, source: "ai", state: cue.state, expression: cue.expression, lookDirection: cue.lookDirection, priority: 75 }));
    if (cue.phase === "complete" || cue.phase === "error") {
      cueTimer.current = window.setTimeout(() => { setAiActive(false); priority.current = 0; setPetEvent((current) => ({ ...current, state: "idle", expression: "neutral", source: "ai" })); }, cue.phase === "error" ? 2200 : 3300);
    }
  }, []);

  useEffect(() => {
    loadBitlingState().then(({ registry, runtime }) => { setRegistry(registry); setRuntime(runtime); }).catch(() => undefined);
    return subscribeBitlingState({ registry: setRegistry, runtime: setRuntime });
  }, []);

  useEffect(() => {
    if (activeDefinition) { showSpeech(greeting(activeDefinition), 3300); setPetEvent({ ...initialEvent, form: "robot", state: "waving", expression: "happy", priority: 50 }); }
  }, [activeDefinition?.manifest.id]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    const interval = window.setInterval(() => setFrameTick((tick) => tick + 1), reducedMotion ? 180 : profile === "highly-active" ? 82 : 108);
    return () => window.clearInterval(interval);
  }, [profile, reducedMotion]);

  useEffect(() => {
    const editable = (target: EventTarget | null) => target instanceof HTMLElement && Boolean(target.closest("input, textarea, select, [contenteditable='true']"));
    const onKeyDown = (event: KeyboardEvent) => {
      const key = manualControlKey({ key: event.key, repeat: event.repeat, metaKey: event.metaKey, ctrlKey: event.ctrlKey, altKey: event.altKey, shiftKey: event.shiftKey, editable: editable(event.target) });
      if (!movementUnlocked || runtime?.movementPaused || !key || manualKeys.current.has(key)) return;
      event.preventDefault();
      manualKeys.current.add(key);
      void invoke<MotionSnapshot>("set_manual_motion", { key, pressed: true }).then(setMotion).catch(() => undefined);
    };
    const onKeyUp = (event: KeyboardEvent) => {
      const key = event.key.toLowerCase();
      if (!manualKeys.current.delete(key)) return;
      event.preventDefault();
      void invoke<MotionSnapshot>("set_manual_motion", { key, pressed: false }).then(setMotion).catch(() => undefined);
    };
    const onBlur = () => releaseManualKeys(true);
    const onVisibility = () => { if (document.hidden) releaseManualKeys(false); };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
      document.removeEventListener("visibilitychange", onVisibility);
      releaseManualKeys(false);
    };
  }, [movementUnlocked, releaseManualKeys, runtime?.movementPaused]);

  useEffect(() => {
    if (!movementUnlocked || runtime?.movementPaused || !active) releaseManualKeys(false);
  }, [active, movementUnlocked, releaseManualKeys, runtime?.activeId, runtime?.movementPaused]);

  useEffect(() => {
    window.clearTimeout(autonomousTimer.current);
    if (!active || runtime?.movementPaused || reducedMotion || aiActive) return;
    const timing = behaviorPolicy(profile, reducedMotion);
    const schedule = () => {
      const delay = timing.autonomousMinMs + Math.random() * (timing.autonomousMaxMs - timing.autonomousMinMs);
      autonomousTimer.current = window.setTimeout(() => {
        if (priority.current === 0 && !chatOpen && !dragging) {
          const state = profile === "calm-productivity" ? "idle" : AUTONOMOUS_STATES[Math.floor(Math.random() * AUTONOMOUS_STATES.length)];
          scheduleEvent({ ...initialEvent, source: "random", state, expression: state === "jumping" ? "excited" : state === "waiting" ? "curious" : "happy", form: petEvent.form, priority: 15 }, 15, profile === "highly-active" ? 1400 : 1900);
          if (Math.random() < timing.speechChance) {
            const lines = PROACTIVE_LINES[activeDefinition?.manifest.id ?? ""] ?? ["I am here when you need me."];
            showSpeech(lines[Math.floor(Math.random() * lines.length)], 2600);
          }
        }
        schedule();
      }, delay);
    };
    schedule(); return () => window.clearTimeout(autonomousTimer.current);
  }, [active, activeDefinition?.manifest.id, aiActive, chatOpen, dragging, petEvent.form, profile, reducedMotion, runtime?.movementPaused, scheduleEvent, showSpeech]);

  useEffect(() => {
    let commandDispose: (() => void) | undefined; let motionDispose: (() => void) | undefined; let cueDispose: (() => void) | undefined; let dockDispose: (() => void) | undefined; let signatureDispose: (() => void) | undefined;
    Promise.all([
      listenSafely<PetCommand>("pet://command", handleCommand),
      listenSafely<MotionSnapshot>("pet://motion", (payload) => {
        setMotion(payload); setMovementUnlocked(payload.unlocked);
        if (payload.boundaryStalled && activeDefinition?.manifest.id === "el-drago") {
          if (!boundaryPauseAnnounced.current) showSpeech("Five edge hits. Drag me clear, or unlock W/A/S/D.", 3200);
          boundaryPauseAnnounced.current = true;
        } else boundaryPauseAnnounced.current = false;
        if (Math.abs(payload.velocityX) > 25) facing.current = payload.velocityX < 0 ? "left" : "right";
        const moving = Math.hypot(payload.velocityX, payload.velocityY) > 25;
        if (moving && !transforming.current && priority.current < 70) setPetEvent((current) => ({ ...current, form: payload.form as PetForm, state: formMotionState(payload.form as PetForm, payload.velocityX >= 0), expression: "neutral" }));
        else if (!moving && payload.phase === "idle" && !transforming.current && priority.current < 70) setPetEvent((current) => ({ ...current, form: payload.form as PetForm, state: "idle", expression: "neutral" }));
      }),
      listenSafely<LivePetCue>("pet://live-cue", applyLiveCue),
      listenSafely<ChatDockSnapshot>("pet://chat-dock", (payload) => setChatOpen(payload.visible)),
      listenSafely<SignatureActionEvent>("bitling://signature-event", (payload) => {
        if (payload.phase === "started") {
          const reactions: Record<string, PetEvent["state"]> = { miso: "waiting", byte: "running", orbit: "review", ember: "jumping" };
          if (payload.bitlingId === "atlas") void transform();
          else if (payload.bitlingId === "el-drago") summonDragonEmperor();
          else if (activeDefinition?.manifest.signatureAction.kind === "custom") revealCustomSpecial();
          else scheduleEvent({ ...initialEvent, source: "user", state: reactions[payload.bitlingId] ?? "waving", expression: "happy", form: "robot", priority: 95 }, 95, payload.bitlingId === "miso" ? 2600 : 1900);
          return;
        }
        if (payload.phase === "completed") {
          showSpeech(payload.message, Math.max(2800, payload.result?.durationMs ?? 0));
          if (payload.result?.targetForm) setPetEvent((current) => ({ ...current, form: payload.result!.targetForm!, state: "idle", expression: "proud" }));
          playCue("success");
          return;
        }
        if ((payload.error ?? "").includes("already active")) { showSpeech(payload.error ?? payload.message, 1800); return; }
        transforming.current = false; priority.current = 0;
        showSpeech(payload.error ?? payload.message, 2600);
      }),
    ]).then(([command, motionEvents, cues, dock, signatures]) => { commandDispose = command; motionDispose = motionEvents; cueDispose = cues; dockDispose = dock; signatureDispose = signatures; }).catch(() => undefined);
    return () => { commandDispose?.(); motionDispose?.(); cueDispose?.(); dockDispose?.(); signatureDispose?.(); };
  }, [activeDefinition?.manifest.id, activeDefinition?.manifest.signatureAction.kind, applyLiveCue, handleCommand, playCue, revealCustomSpecial, scheduleEvent, showSpeech, summonDragonEmperor, transform]);

  useEffect(() => () => {
    [clickTimer.current, controlsTimer.current, speechTimer.current, cueTimer.current, hoverTimer.current, autonomousTimer.current, priorityTimer.current].forEach((timer) => window.clearTimeout(timer));
    releaseManualKeys(false); window.clearInterval(transformTimer.current); window.clearInterval(spiritFrameTimer.current); window.clearTimeout(spiritEndTimer.current); window.clearTimeout(customSpecialEndTimer.current); void audio.current?.close();
  }, [releaseManualKeys]);

  // Pointer capture is lost when the app deactivates (for example, while
  // switching spaces or dragging past another window). Clear the native drag
  // anchor as well, otherwise the next drag can inherit a stale grab point.
  useEffect(() => {
    const cancelDragOnDeactivate = () => {
      if (!dragSession.current) return;
      dragSession.current = undefined;
      setDragging(false);
      priority.current = 0;
      suppressClick.current = false;
      void invoke("end_pet_drag").catch(() => undefined);
    };
    const onVisibilityChange = () => { if (document.visibilityState !== "visible") cancelDragOnDeactivate(); };
    window.addEventListener("blur", cancelDragOnDeactivate);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      window.removeEventListener("blur", cancelDragOnDeactivate);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, []);

  function pointerLook(event: React.PointerEvent) {
    const rect = event.currentTarget.getBoundingClientRect();
    const localX = event.clientX - rect.left; const localY = event.clientY - rect.top;
    const angle = (Math.atan2(localX - rect.width / 2, -(localY - rect.height / 2)) * 180 / Math.PI + 360) % 360;
    lastPointer.current = { screenX: event.screenX, screenY: event.screenY, localX, localY, at: Date.now() };
    if (!transforming.current && petEvent.form === "robot") setPetEvent((current) => ({ ...current, lookDirection: angle }));
    const session = dragSession.current;
    if (!session || session.pointerId !== event.pointerId) return;
    if (!session.active && Math.hypot(event.clientX - session.startX, event.clientY - session.startY) < 4) return;
    if (!session.active) {
      session.active = true; suppressClick.current = true; setDragging(true); priority.current = 100;
      scheduleEvent({ ...initialEvent, source: "user", state: "jumping", expression: "excited", form: petEvent.form, priority: 100 }, 100, 900);
    }
    void invoke("drag_pet_to", { grabX: session.grabX, grabY: session.grabY }).catch(() => undefined);
  }

  function enter() {
    setHovering(true); window.clearTimeout(hoverTimer.current);
    hoverTimer.current = window.setTimeout(() => scheduleEvent({ ...initialEvent, source: "user", state: "waiting", expression: "curious", form: petEvent.form, lookDirection: petEvent.lookDirection, priority: 55 }, 55, 1100), 420);
  }
  function leave() { setHovering(false); window.clearTimeout(hoverTimer.current); }

  function petClick() {
    if (suppressClick.current) { suppressClick.current = false; return; }
    clickCount.current += 1; window.clearTimeout(clickTimer.current);
    clickTimer.current = window.setTimeout(() => {
      const count = clickCount.current; clickCount.current = 0;
      if (count >= 3) { revealControls(); showSpeech("Hidden controls revealed.", 1500); return; }
      if (count === 2) { void toggleMovement(); return; }
      scheduleEvent({ ...initialEvent, source: "user", state: "waving", expression: "happy", form: petEvent.form, priority: 90 }, 90, 1500);
      showSpeech(activeDefinition?.manifest.id === "miso" ? "Mrrp." : activeDefinition?.manifest.id === "orbit" ? "Contact acknowledged." : "Hello there.", 1450); playCue("pat");
    }, PET_MULTI_CLICK_WINDOW_MS);
  }

  async function pointerDown(event: React.PointerEvent) {
    if (event.button !== 0) return;
    const hitbox = event.currentTarget.getBoundingClientRect();
    const shell = event.currentTarget.closest(".pet-shell")?.getBoundingClientRect() ?? hitbox;
    const grabX = event.clientX - shell.left;
    const grabY = event.clientY - shell.top;
    dragSession.current = { pointerId: event.pointerId, startX: event.clientX, startY: event.clientY, grabX, grabY, active: false };
    event.currentTarget.setPointerCapture(event.pointerId);
    void invoke("begin_pet_drag", { grabX, grabY }).catch(() => undefined);
  }
  function pointerUp(event: React.PointerEvent) {
    const session = dragSession.current;
    if (!session || session.pointerId !== event.pointerId) return;
    dragSession.current = undefined;
    void invoke("end_pet_drag").catch(() => undefined);
    if (!session.active) { try { event.currentTarget.releasePointerCapture(event.pointerId); } catch { /* released */ } return; }
    setDragging(false); try { event.currentTarget.releasePointerCapture(event.pointerId); } catch { /* released */ }
    void invoke("persist_pet_position").catch(() => undefined); priority.current = 0;
    scheduleEvent({ ...initialEvent, source: "user", state: "review", expression: "proud", form: petEvent.form, priority: 92 }, 92, 1300); playCue("land"); showSpeech("Landed.", 1100);
  }
  function pointerCancel(event: React.PointerEvent) {
    const session = dragSession.current;
    if (!session || session.pointerId !== event.pointerId) return;
    dragSession.current = undefined; setDragging(false); priority.current = 0; suppressClick.current = false;
    try { event.currentTarget.releasePointerCapture(event.pointerId); } catch { /* already released */ }
    void invoke("end_pet_drag").catch(() => undefined);
    void invoke("persist_pet_position").catch(() => undefined);
  }

  const focusCurl = activeDefinition?.manifest.id === "miso" && runtime?.timer?.running && runtime.timer.bitlingId === "miso" && priority.current < 70;
  const renderedEvent = focusCurl ? { ...petEvent, state: "waiting" as const, expression: "neutral" as const } : petEvent;
  const baseFrame = frameFor(renderedEvent, frameTick, transformSnapshot);
  const spriteUrl = bitlingAssetUrl(activeDefinition?.manifest.assets.spritesheet);
  const vehicleUrl = bitlingAssetUrl(activeDefinition?.manifest.assets.vehicleAtlas);
  const signatureAtlasUrl = bitlingAssetUrl(activeDefinition?.manifest.assets.signatureAtlas);
  const isAtlasVehicle = activeDefinition?.manifest.id === "atlas" && (transformSnapshot.phase !== "idle" || petEvent.form === "truck");
  const frame = { ...baseFrame, atlas: isAtlasVehicle ? (vehicleUrl || baseFrame.atlas) : (spriteUrl || baseFrame.atlas) };
  const pictureUrl = bitlingAssetUrl(activeDefinition?.manifest.assets.portrait ?? activeDefinition?.manifest.assets.proceduralSvg);
  const useSprite = activeDefinition?.manifest.renderer === "sprite-v2" && Boolean(spriteUrl);
  const showSpiritSummon = activeDefinition?.manifest.id === "el-drago" && Boolean(signatureAtlasUrl) && Boolean(spiritSummon);
  const isElDragoSpinner = activeDefinition?.manifest.id === "el-drago" && useSprite && !showSpiritSummon;
  const spriteStyle = { width: CELL_WIDTH, height: CELL_HEIGHT, backgroundImage: `url(${frame.atlas})`, backgroundPosition: `${-frame.column * CELL_WIDTH}px ${-frame.row * CELL_HEIGHT}px`, transform: `scale(${frame.scale ?? 1}) scaleX(${frame.flipX ? -1 : 1})` };
  const elDragoFaceBoltStyle = { width: CELL_WIDTH, height: CELL_HEIGHT, backgroundImage: `url(${spriteUrl})`, backgroundPosition: "0 0" };
  const colorStyle = { "--pet-primary": activeDefinition?.manifest.personality.palette[0] ?? "#d66d52", "--pet-secondary": activeDefinition?.manifest.personality.palette[1] ?? "#263d54", "--pet-accent": activeDefinition?.manifest.personality.palette[2] ?? "#5ed9d0" } as React.CSSProperties;

  useEffect(() => {
    const rotor = rotorRef.current;
    if (!rotor || !isElDragoSpinner) return;
    const revolutionMs = reducedMotion ? 900 : 320;
    const startedAt = performance.now();
    let animationFrame = 0;
    const spin = (now: number) => {
      const angle = -((now - startedAt) / revolutionMs * 360 % 360);
      rotor.style.setProperty("--el-drago-spin", `${angle}deg`);
      animationFrame = window.requestAnimationFrame(spin);
    };
    animationFrame = window.requestAnimationFrame(spin);
    return () => window.cancelAnimationFrame(animationFrame);
  }, [isElDragoSpinner, reducedMotion]);

  return <main className={`pet-shell bitling-pet-shell ${active ? "is-active" : "is-inactive"} ${movementUnlocked ? "is-unlocked" : ""} ${petEvent.form === "truck" ? "is-truck" : ""} phase-${motion.phase} profile-${profile} ${reducedMotion ? "reduced-motion" : ""} bitling-${activeDefinition?.manifest.id ?? "none"}`} style={colorStyle} aria-label={`${activeDefinition?.nickname ?? "Bitling"} desktop companion`}>
    <section className="pet-stage">
      {speech && <div className="speech-bubble" role="status"><small>{activeDefinition?.nickname?.toUpperCase()}</small>{speech}</div>}
      {runtime?.timer?.running && <div className="pet-timer"><i />{formatPetTimer(runtime.timer.remainingSeconds)}</div>}
      {controlsOpen && <div className="pet-controls" onPointerDown={(event) => event.stopPropagation()}>
        <button className="icon-button" onClick={() => { void toggleChat(); setControlsOpen(false); }} aria-label="Open chat" title="Chat">◌</button>
        <button className={`icon-button ${movementUnlocked ? "active" : ""}`} onClick={() => { void toggleMovement(); setControlsOpen(false); }} aria-label="Toggle movement" title="Move">✣</button>
        <button className="icon-button" onClick={() => { void openPlatform("home"); setControlsOpen(false); }} aria-label="Open Bitling AI" title="Bitling AI">✦</button>
      </div>}
      <div className={`pet-hitbox ${hovering ? "hovering" : ""} ${dragging ? "dragging" : ""}`} onClick={petClick} onPointerEnter={enter} onPointerLeave={leave} onPointerDown={(event) => void pointerDown(event)} onPointerMove={pointerLook} onPointerUp={pointerUp} onPointerCancel={pointerCancel} title="Drag to reposition · single-click to pat · double-click to unlock W/A/S/D · triple-click for controls">
        {customSpecial && <><div className={`custom-signature-effect ${customSpecial.reduced ? "is-static" : ""}`} aria-hidden="true"><i /><b /></div><span className="custom-signature-status">{customSpecial.label}</span></>}
        {showSpiritSummon ? <><div className={`sprite signature-summon ${spiritSummon?.reduced ? "is-static" : ""}`} style={{ width: CELL_WIDTH, height: CELL_HEIGHT, backgroundImage: `url(${signatureAtlasUrl})`, backgroundPosition: `${-(spiritSummon?.frame ?? 0) * CELL_WIDTH}px 0` }} /><span className="signature-status">DRAGON EMPEROR</span></>
          : isElDragoSpinner ? <div className="el-drago-spinner" aria-label="El Drago is spinning"><div ref={rotorRef} className="sprite el-drago-rotor" style={spriteStyle} /><div className="sprite el-drago-face-bolt" style={elDragoFaceBoltStyle} /></div>
          : useSprite ? <div className="sprite" style={spriteStyle} />
            : pictureUrl ? <img className="cutout-pet" src={pictureUrl} alt="" />
            : <div className="runtime-procedural-pet"><i /><b /><span /></div>}
      </div>
      {(motion.boundaryStalled || (!motion.unlocked && Math.hypot(motion.velocityX, motion.velocityY) > 25)) && <span className="travel-indicator">{motion.boundaryStalled ? "EDGE PAUSED" : runtime?.movementPaused ? "PAUSED" : "TRAVELLING"}</span>}
    </section>
  </main>;
}

function formatPetTimer(seconds: number) { return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`; }
