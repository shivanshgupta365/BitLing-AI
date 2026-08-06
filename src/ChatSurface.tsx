import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ACTIVITY_PROFILES, definitionFor } from "./bitlings";
import { cancelProvider, deriveLiveCue, getProviderStatuses, sanitizePetText, startProvider, useReadyProviderOrLocal } from "./provider";
import {
  deactivateBitling,
  emitSafely,
  listenSafely,
  loadBitlingState,
  openPlatform,
  runSignatureAction,
  setActivityProfile,
  setMovementPaused,
  subscribeBitlingState,
  switchBitling,
  updateNickname,
  updateRuntimePreferences,
} from "./runtime";
import type { ActivityProfile, AppSettings, ChatDockSnapshot, ChatMessage, ProviderChunk, RegistrySnapshot, RuntimeSnapshot } from "./types";
import { DEFAULT_SETTINGS } from "./types";

function storedSettings(): AppSettings {
  try { return { ...DEFAULT_SETTINGS, ...JSON.parse(localStorage.getItem("bitling-settings") ?? localStorage.getItem("atlas-settings") ?? "{}") }; }
  catch { return DEFAULT_SETTINGS; }
}

function providerName(settings: AppSettings) {
  if (settings.provider === "local-slm") return "ON-DEVICE BRAIN";
  if (settings.provider === "codex-cli") return "CODEX";
  if (settings.provider === "claude-cli") return "CLAUDE";
  if (settings.provider === "gemini-api") return "GEMINI";
  if (settings.provider === "anthropic-api") return "ANTHROPIC";
  if (settings.provider === "openai-compatible") return "COMPATIBLE";
  return "OPENAI";
}

export default function ChatSurface() {
  const [settings, setSettings] = useState<AppSettings>(storedSettings);
  const [registry, setRegistry] = useState<RegistrySnapshot>();
  const [runtime, setRuntime] = useState<RuntimeSnapshot>();
  const [dock, setDock] = useState<ChatDockSnapshot>({ side: "right", x: 0, y: 0, width: 360, height: 480, visible: false, form: "robot", petBounds: { x: 0, y: 0, width: 192, height: 208 } });
  const [tab, setTab] = useState<"chat" | "control">("chat");
  const [draft, setDraft] = useState("");
  const [thinking, setThinking] = useState(false);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [pinned, setPinned] = useState(false);
  const [nickname, setNickname] = useState("");
  const [timerMinutes, setTimerMinutes] = useState(25);
  const [status, setStatus] = useState<string>();
  const [editing, setEditing] = useState(false);
  const requestRef = useRef<string | undefined>(undefined);
  const rawRef = useRef("");
  const cueAtRef = useRef(0);
  const dockSideRef = useRef<"left" | "right">("right");
  const messagesRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const idleTimer = useRef<number | undefined>(undefined);

  const activeDefinition = useMemo(() => registry ? definitionFor(registry, runtime?.activeId ?? registry.selectedId) : undefined, [registry, runtime?.activeId]);
  const activeId = activeDefinition?.manifest.id;

  useEffect(() => {
    loadBitlingState().then(({ registry, runtime }) => { setRegistry(registry); setRuntime(runtime); setNickname(definitionFor(registry, runtime.activeId)?.nickname ?? ""); });
    const disposeState = subscribeBitlingState({ registry: (value) => { setRegistry(value); const entry = definitionFor(value, value.activeId); if (entry) setNickname(entry.nickname); }, runtime: setRuntime });
    let configDispose: (() => void) | undefined; let dockDispose: (() => void) | undefined; let chunkDispose: (() => void) | undefined; let focusDispose: (() => void) | undefined;
    Promise.all([
      listenSafely<AppSettings>("pet://chat-config", (payload) => {
        setSettings((current) => {
          if (
            requestRef.current
            && (current.provider !== payload.provider
              || current.model !== payload.model
              || current.baseUrl !== payload.baseUrl)
          ) {
            void cancelProvider(requestRef.current);
          }
          return payload;
        });
        localStorage.setItem("bitling-settings", JSON.stringify(payload));
      }),
      listenSafely<ChatDockSnapshot>("pet://chat-dock", (payload) => { dockSideRef.current = payload.side; setDock(payload); if (!payload.visible) { inputRef.current?.blur(); void invoke("set_text_entry_active", { active: false }).catch(() => undefined); } }),
      listenSafely("pet://chat-focus", () => window.setTimeout(() => inputRef.current?.focus(), 40)),
      listenSafely<ProviderChunk>("pet://provider-chunk", (chunk) => {
        if (chunk.requestId !== requestRef.current) return;
        if (chunk.error) { setMessages((current) => current.map((message) => message.id === chunk.requestId ? { ...message, role: "system", text: chunk.error! } : message)); void emitSafely("pet://live-cue", deriveLiveCue(chunk.error, "error", dockSideRef.current, chunk.requestId)); return; }
        if (!chunk.delta) return; rawRef.current += chunk.delta; const clean = sanitizePetText(rawRef.current);
        setMessages((current) => current.map((message) => message.id === chunk.requestId ? { ...message, text: clean } : message));
        if (Date.now() - cueAtRef.current > 140) { cueAtRef.current = Date.now(); void emitSafely("pet://live-cue", deriveLiveCue(clean, "stream", dockSideRef.current, chunk.requestId)); }
      }),
    ]).then(([config, dockListener, focusEvents, chunks]) => { configDispose = config; dockDispose = dockListener; focusDispose = focusEvents; chunkDispose = chunks; void emitSafely("pet://request-chat-config"); }).catch(() => undefined);
    return () => { disposeState(); configDispose?.(); dockDispose?.(); focusDispose?.(); chunkDispose?.(); void invoke("set_text_entry_active", { active: false }).catch(() => undefined); };
  }, []);

  useEffect(() => {
    void getProviderStatuses({
      "codex-cli": settings.codexCliPath,
      "claude-cli": settings.claudeCliPath,
    }).then((statuses) => {
      setSettings((current) => {
        const next = useReadyProviderOrLocal(current, statuses);
        if (next !== current) {
          localStorage.setItem("bitling-settings", JSON.stringify(next));
          void emitSafely("pet://chat-config", next);
        }
        return next;
      });
    });
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => { const node = messagesRef.current; if (node) node.scrollTop = node.scrollHeight; }, [messages, thinking]);

  function resetIdle() {
    window.clearTimeout(idleTimer.current);
    if (pinned || editing || thinking) return;
    idleTimer.current = window.setTimeout(() => void closeChat(), 45_000);
  }

  useEffect(() => {
    resetIdle();
    const onKey = (event: KeyboardEvent) => { if (event.key === "Escape") { event.preventDefault(); void closeChat(); } else resetIdle(); };
    const onPointer = () => resetIdle();
    const onBlur = () => { if (!pinned && !editing && !thinking) window.setTimeout(() => { if (!document.hasFocus()) void closeChat(); }, 300); };
    window.addEventListener("keydown", onKey); window.addEventListener("pointerdown", onPointer); window.addEventListener("blur", onBlur);
    return () => { window.clearTimeout(idleTimer.current); window.removeEventListener("keydown", onKey); window.removeEventListener("pointerdown", onPointer); window.removeEventListener("blur", onBlur); };
  }, [editing, pinned, thinking]); // eslint-disable-line react-hooks/exhaustive-deps

  async function closeChat() { await invoke("set_text_entry_active", { active: false }).catch(() => undefined); await invoke("set_chat_visible", { visible: false, focus: false }).catch(() => undefined); }

  function addSystem(text: string) { setMessages((current) => [...current, { id: crypto.randomUUID(), role: "system", text }]); setStatus(text); }

  async function localCommand(prompt: string) {
    if (!prompt.startsWith("/")) return false;
    const [command, ...args] = prompt.slice(1).trim().split(/\s+/); const value = args.join(" ");
    try {
      if (command === "help") addSystem("/move x y · /pause · /resume · /signature [minutes] · /transform · /switch name · /energy high|playful|calm · /sound on|off · /reduced on|off · /open · /deactivate");
      else if (command === "pause") { setRuntime(await setMovementPaused(true)); addSystem("Movement paused."); }
      else if (command === "resume") { setRuntime(await setMovementPaused(false)); addSystem("Movement resumed."); }
      else if (command === "move") { const [x, y] = args.map(Number); if (!Number.isFinite(x) || !Number.isFinite(y)) throw new Error("Use /move x y"); await invoke("move_pet_to_point", { x, y }); addSystem(`Moving to ${x}, ${y}.`); }
      else if (command === "signature") { const result = await runSignatureAction(Number(args[0]) || undefined); addSystem(result.message); }
      else if (command === "transform") { if (activeId !== "atlas") throw new Error("Transform belongs to Atlas."); await emitSafely("pet://command", "transform"); addSystem("Atlas transformation requested."); }
      else if (command === "switch") { const entry = [...(registry?.bundled ?? []), ...(registry?.user ?? [])].find((item) => item.manifest.id === value.toLowerCase() || item.nickname.toLowerCase() === value.toLowerCase()); if (!entry) throw new Error("That Bitling is not installed."); await switchBitling(entry.manifest.id); addSystem(`Switched to ${entry.nickname}.`); }
      else if (command === "energy") { const profiles: Record<string, ActivityProfile> = { high: "highly-active", active: "highly-active", playful: "playful-polite", calm: "calm-productivity" }; const profile = profiles[args[0]]; if (!profile) throw new Error("Use high, playful, or calm."); setRuntime(await setActivityProfile(profile)); addSystem(`Energy mode: ${profile.replaceAll("-", " ")}.`); }
      else if (command === "sound") { const enabled = args[0] === "on"; if (!enabled && args[0] !== "off") throw new Error("Use /sound on or /sound off"); setRuntime(await updateRuntimePreferences({ soundEnabled: enabled })); addSystem(`Sound ${enabled ? "on" : "off"}.`); }
      else if (command === "reduced") { const enabled = args[0] === "on"; if (!enabled && args[0] !== "off") throw new Error("Use /reduced on or /reduced off"); setRuntime(await updateRuntimePreferences({ reducedMotion: enabled })); addSystem(`Reduced Motion ${enabled ? "on" : "off"}.`); }
      else if (command === "open") { await openPlatform("home"); addSystem("Opened Bitling AI."); }
      else if (command === "deactivate") { await deactivateBitling(); addSystem("Companion deactivated. Menu-bar process remains available."); }
      else return false;
    } catch (error) { addSystem(error instanceof Error ? error.message : String(error)); }
    return true;
  }

  async function sendMessage() {
    const prompt = draft.trim(); if (!prompt || thinking) return; setDraft("");
    if (await localCommand(prompt)) return;
    if (settings.provider === "local-slm" && !settings.localBrainEnabled) {
      addSystem("The on-device brain is disabled. Enable it in Intelligence or choose another provider.");
      return;
    }
    const requestId = crypto.randomUUID(); requestRef.current = requestId; rawRef.current = ""; cueAtRef.current = 0; setThinking(true);
    setMessages((current) => [...current, { id: crypto.randomUUID(), role: "user", text: prompt }, { id: requestId, role: "assistant", text: "" }]);
    await emitSafely("pet://live-cue", deriveLiveCue("", "start", dock.side, requestId));
    try {
      const cliPath = settings.provider === "codex-cli" ? settings.codexCliPath : settings.provider === "claude-cli" ? settings.claudeCliPath : undefined;
      const response = await startProvider({ requestId, provider: settings.provider, model: settings.model, prompt, secretName: settings.secretName, baseUrl: settings.baseUrl || undefined, cliPath: cliPath || undefined });
      const clean = sanitizePetText(response.text); rawRef.current = response.text;
      setMessages((current) => current.map((message) => message.id === requestId ? { ...message, text: clean } : message)); await emitSafely("pet://live-cue", deriveLiveCue(clean, "complete", dock.side, requestId));
    } catch (error) { const text = error instanceof Error ? error.message : "Provider request failed."; setMessages((current) => current.map((message) => message.id === requestId ? { ...message, role: "system", text } : message)); await emitSafely("pet://live-cue", deriveLiveCue(text, "error", dock.side, requestId)); }
    finally { setThinking(false); requestRef.current = undefined; }
  }

  async function saveNickname() { if (!activeId || !nickname.trim()) return; await updateNickname(activeId, nickname.trim()); setEditing(false); setStatus("Nickname updated."); }
  async function preference(values: Partial<Pick<RuntimeSnapshot, "soundEnabled" | "reducedMotion" | "followForegroundDisplay">>) { setRuntime(await updateRuntimePreferences(values)); }

  return <main className={`chat-surface dock-${dock.side}`} aria-label={`${activeDefinition?.nickname ?? "Bitling"} chat and Control Dock`}>
    <section className="chat-window bitling-chat-window">
      <header className="chat-header"><div><span>{activeDefinition?.nickname?.toUpperCase() ?? "BITLING"} LINK</span><small>{providerName(settings)} · {settings.model}</small></div><div className="chat-header-actions"><button className={pinned ? "active" : ""} onClick={() => setPinned((value) => !value)} aria-label={pinned ? "Unpin chat" : "Pin chat"}>⌖</button><button onClick={() => void closeChat()} aria-label="Close chat">×</button></div></header>
      <div className="dock-tabs"><button className={tab === "chat" ? "active" : ""} onClick={() => setTab("chat")}>Chat</button><button className={tab === "control" ? "active" : ""} onClick={() => setTab("control")}>Control Dock</button></div>
      {tab === "chat" ? <>
        <div className="messages" ref={messagesRef} aria-live="polite">{messages.length === 0 && <div className="empty-message"><strong>{activeDefinition?.nickname} is listening.</strong><br />Ask anything or type <code>/help</code> for local controls.</div>}{messages.map((message) => <div key={message.id} className={`message ${message.role}`}><span>{message.role === "assistant" ? activeDefinition?.nickname?.toUpperCase() : message.role === "user" ? "YOU" : "LOCAL"}</span>{message.text || (thinking && message.id === requestRef.current ? "Thinking…" : "")}</div>)}</div>
        <form className="chat-form" onSubmit={(event) => { event.preventDefault(); void sendMessage(); }}><input ref={inputRef} value={draft} onFocus={() => { setEditing(true); void invoke("set_text_entry_active", { active: true }).catch(() => undefined); }} onBlur={() => { setEditing(false); void invoke("set_text_entry_active", { active: false }).catch(() => undefined); }} onChange={(event) => setDraft(event.target.value)} placeholder={`Message ${activeDefinition?.nickname ?? "your Bitling"} or /command…`} aria-label="Message active Bitling" /><button type="submit" disabled={thinking} aria-label="Send message">{thinking ? "…" : "↗"}</button>{thinking && <button type="button" onClick={() => requestRef.current && void cancelProvider(requestRef.current)} aria-label="Cancel response">■</button>}</form>
      </> : <div className="control-dock">
        <section className="dock-identity"><div className={`dock-avatar bitling-${activeId}`} style={{ "--pet-primary": activeDefinition?.manifest.personality.palette[0], "--pet-secondary": activeDefinition?.manifest.personality.palette[1] } as React.CSSProperties}><i /><b /></div><div>{editing ? <form onSubmit={(event) => { event.preventDefault(); void saveNickname(); }}><input value={nickname} onChange={(event) => setNickname(event.target.value)} autoFocus /><button>✓</button></form> : <h2>{activeDefinition?.nickname}<button onClick={() => setEditing(true)}>✎</button></h2>}<p>{activeDefinition?.manifest.role}</p></div><span className={runtime?.activeId ? "live" : "off"}>{runtime?.activeId ? "● LIVE" : "○ OFF"}</span></section>
        <section className="dock-section move-section"><div className="dock-section-title"><span>MOVE TO POINT</span><small>{runtime?.currentDisplay}</small></div><button className="move-pad" onClick={(event) => { const rect = event.currentTarget.getBoundingClientRect(); const x = (event.clientX - rect.left) / rect.width * 1200; const y = (event.clientY - rect.top) / rect.height * 760; void invoke("move_pet_to_point", { x, y }).then(() => setStatus(`Moving to ${Math.round(x)}, ${Math.round(y)}.`)).catch((error) => setStatus(String(error))); }}><i className="display-outline" /><b>Click a destination</b></button><div className="move-actions"><button onClick={() => void setMovementPaused(!runtime?.movementPaused).then(setRuntime)}>{runtime?.movementPaused ? "▶ Resume" : "Ⅱ Pause"}</button><button className={runtime?.followForegroundDisplay ? "active" : ""} onClick={() => void preference({ followForegroundDisplay: !runtime?.followForegroundDisplay })}>⌁ Follow display</button></div></section>
        <section className="dock-section"><div className="dock-section-title"><span>QUICK CONTROLS</span></div><div className="quick-control-grid"><button onClick={() => void runSignatureAction(timerMinutes).then((result) => setStatus(result.message))}>✦ <span>{activeDefinition?.manifest.signatureAction.label}</span></button>{activeId === "atlas" && <button onClick={() => void emitSafely("pet://command", "transform")}>⇄ <span>Transform</span></button>}{activeId === "byte" && <><button onClick={() => void invoke("open_launcher_target", { target: "applications" })}>▦ <span>Applications</span></button><button onClick={() => void invoke("open_launcher_target", { target: "recent" })}>◷ <span>Recent files</span></button></>}<button onClick={() => void openPlatform("home")}>⌂ <span>Open Bitling AI</span></button></div>{activeId === "miso" && <label className="timer-control"><span>Focus minutes</span><input type="number" min="1" max="180" value={timerMinutes} onChange={(event) => setTimerMinutes(Number(event.target.value))} /></label>}</section>
        <section className="dock-section"><div className="dock-section-title"><span>ENERGY MODE</span><small>Applies now</small></div><div className="dock-energy">{ACTIVITY_PROFILES.map((profile) => <button key={profile.id} className={runtime?.activityProfile === profile.id ? "active" : ""} onClick={() => void setActivityProfile(profile.id).then(setRuntime)} title={profile.name}>{profile.id === "playful-polite" ? "✦" : profile.id === "highly-active" ? "⚡" : "◌"}<span>{profile.name.replace(" but polite", "")}</span></button>)}</div></section>
        <section className="dock-section dock-toggles"><label><span>Sound</span><input type="checkbox" checked={runtime?.soundEnabled ?? true} onChange={(event) => void preference({ soundEnabled: event.target.checked })} /><i /></label><label><span>Reduced Motion</span><input type="checkbox" checked={runtime?.reducedMotion ?? false} onChange={(event) => void preference({ reducedMotion: event.target.checked })} /><i /></label></section>
        <section className="dock-section switcher"><select value={activeId} onChange={(event) => void switchBitling(event.target.value)}>{[...(registry?.bundled ?? []), ...(registry?.user ?? [])].filter((entry) => entry.valid).map((entry) => <option key={entry.manifest.id} value={entry.manifest.id}>Switch to {entry.nickname}</option>)}</select><button className="deactivate" onClick={() => void deactivateBitling().then(() => closeChat())}>Deactivate</button></section>
        {status && <div className="dock-status">{status}</div>}
      </div>}
    </section>
  </main>;
}
