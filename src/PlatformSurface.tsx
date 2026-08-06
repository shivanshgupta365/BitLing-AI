import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ACTIVITY_PROFILES, definitionFor, draftFromPrompt } from "./bitlings";
import { paletteFromPixels } from "./creator";
import { getProviderStatuses, saveSecret, useReadyProviderOrLocal } from "./provider";
import {
  bitlingAssetUrl,
  deactivateBitling,
  deleteBitling,
  duplicateBitling,
  emitSafely,
  installBitling,
  listenSafely,
  launchSelectedBitling,
  loadBitlingState,
  openPlatform,
  runSignatureAction,
  shutdownApp,
  selectBitling,
  setActivityProfile,
  subscribeBitlingState,
  switchBitling,
  updateNickname,
  updateRuntimePreferences,
} from "./runtime";
import type {
  ActivityProfile,
  AppSettings,
  BitlingDefinition,
  BitlingDraft,
  CreatorPicture,
  CreatorSourceMode,
  ProviderId,
  ProviderStatus,
  RegistrySnapshot,
  RuntimeSnapshot,
} from "./types";
import { DEFAULT_SETTINGS } from "./types";

type Destination = "home" | "bitlings" | "create" | "intelligence" | "settings";

const NAV: { id: Destination; label: string; icon: string }[] = [
  { id: "home", label: "Home", icon: "⌂" },
  { id: "bitlings", label: "Bitlings", icon: "✦" },
  { id: "create", label: "Create", icon: "+" },
  { id: "intelligence", label: "Intelligence", icon: "◉" },
  { id: "settings", label: "Settings", icon: "⚙" },
];

function storedSettings(): AppSettings {
  try { return { ...DEFAULT_SETTINGS, ...JSON.parse(localStorage.getItem("bitling-settings") ?? localStorage.getItem("atlas-settings") ?? "{}") }; }
  catch { return DEFAULT_SETTINGS; }
}

function formatSeconds(seconds?: number) {
  const value = Math.max(0, seconds ?? 0);
  return `${String(Math.floor(value / 60)).padStart(2, "0")}:${String(value % 60).padStart(2, "0")}`;
}

function CompanionVisual({ definition, animated = true, size = "large" }: { definition?: BitlingDefinition; animated?: boolean; size?: "small" | "large" }) {
  if (!definition) return <div className="companion-visual is-empty" />;
  const { manifest } = definition;
  const sprite = bitlingAssetUrl(manifest.assets.spritesheet);
  const portrait = bitlingAssetUrl(manifest.assets.portrait ?? manifest.assets.proceduralSvg);
  const colors = manifest.personality.palette;
  return (
    <div
      className={`companion-visual visual-${size} bitling-${manifest.id} renderer-${manifest.renderer} ${animated ? "is-animated" : ""}`}
      style={{ "--pet-primary": colors[0], "--pet-secondary": colors[1], "--pet-accent": colors[2] } as React.CSSProperties}
      role="img"
      aria-label={manifest.accessibilityText}
    >
      <div className="companion-aura" />
      {manifest.renderer === "sprite-v2" && sprite
        ? <div className="preview-sprite" style={{ backgroundImage: `url(${sprite})` }} />
        : portrait
          ? <img src={portrait} alt="" />
          : <div className="procedural-fallback"><i /><b /><span /></div>}
    </div>
  );
}

function StatusPill({ children, tone = "neutral" }: { children: React.ReactNode; tone?: "neutral" | "good" | "warm" | "bad" }) {
  return <span className={`status-pill tone-${tone}`}>{children}</span>;
}

export default function PlatformSurface() {
  const [destination, setDestination] = useState<Destination>("home");
  const [registry, setRegistry] = useState<RegistrySnapshot>();
  const [runtime, setRuntime] = useState<RuntimeSnapshot>();
  const [settings, setSettings] = useState<AppSettings>(storedSettings);
  const [busy, setBusy] = useState<string>();
  const [notice, setNotice] = useState<{ tone: "good" | "bad"; text: string }>();

  useEffect(() => {
    loadBitlingState().then(({ registry, runtime }) => { setRegistry(registry); setRuntime(runtime); }).catch((error) => setNotice({ tone: "bad", text: String(error) }));
    const disposeState = subscribeBitlingState({ registry: setRegistry, runtime: setRuntime });
    let disposeNavigation: (() => void) | undefined;
    let disposeChatConfigRequest: (() => void) | undefined;
    void listenSafely<string>("bitling://navigate", (payload) => {
      if (NAV.some((item) => item.id === payload)) setDestination(payload as Destination);
    }).then((dispose) => { disposeNavigation = dispose; });
    void listenSafely("pet://request-chat-config", () => {
      void emitSafely("pet://chat-config", storedSettings());
    }).then((dispose) => { disposeChatConfigRequest = dispose; });
    return () => { disposeState(); disposeNavigation?.(); disposeChatConfigRequest?.(); };
  }, []);

  useEffect(() => {
    void getProviderStatuses({
      "codex-cli": settings.codexCliPath,
      "claude-cli": settings.claudeCliPath,
    }).then((statuses) => setSettings((current) => useReadyProviderOrLocal(current, statuses)));
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    localStorage.setItem("bitling-settings", JSON.stringify(settings));
    localStorage.setItem("atlas-settings", JSON.stringify(settings));
    void emitSafely("pet://chat-config", settings);
  }, [settings]);

  const selected = registry ? definitionFor(registry, registry.selectedId) : undefined;
  const active = registry ? definitionFor(registry, registry.activeId) : undefined;

  async function run(label: string, action: () => Promise<unknown>, success?: string) {
    setBusy(label); setNotice(undefined);
    try { await action(); if (success) setNotice({ tone: "good", text: success }); }
    catch (error) { setNotice({ tone: "bad", text: error instanceof Error ? error.message : String(error) }); }
    finally { setBusy(undefined); }
  }

  async function choose(id: string) {
    await run(`select-${id}`, async () => { const next = await selectBitling(id); setRegistry(next); }, `${definitionFor(registry!, id)?.manifest.name ?? id} selected. Launch when you are ready.`);
  }

  async function activate(id?: string) {
    await run("launch", async () => {
      if (id && id !== registry?.selectedId) await selectBitling(id);
      const ticket = id ? await switchBitling(id) : await launchSelectedBitling();
      if (ticket.status !== "committed") throw new Error("The switch did not commit.");
    }, `${definitionFor(registry!, id ?? registry?.selectedId)?.nickname ?? "Bitling"} is now on your desktop.`);
  }

  if (!registry || !runtime) {
    return <main className="platform-loading"><div className="loading-pet"><img src="/brand/bitling-ai-mark.png" alt="" /></div><h1>Waking your Bitlings…</h1><p>Loading the local registry and runtime.</p></main>;
  }

  return (
    <main className="platform-shell">
      <aside className="platform-sidebar">
        <div className="brand-lockup"><img className="brand-mark" src="/brand/bitling-ai-mark.png" alt="" /><div><strong>Bitling AI</strong><small>Creator platform</small></div></div>
        <nav aria-label="Bitling AI destinations">
          {NAV.map((item) => <button key={item.id} className={destination === item.id ? "active" : ""} onClick={() => setDestination(item.id)}><span>{item.icon}</span>{item.label}{item.id === "create" && <b>NEW</b>}</button>)}
        </nav>
        <div className="sidebar-companion">
          <CompanionVisual definition={active ?? selected} size="small" />
          <div><small>{active ? "ON YOUR DESKTOP" : "READY TO LAUNCH"}</small><strong>{active?.nickname ?? selected?.nickname}</strong><span>{runtime.activityProfile.replaceAll("-", " ")}</span></div>
        </div>
        <div className="privacy-stamp"><span>⌾</span><div><strong>Local by default</strong><small>Keys stay in Keychain. Packs stay on this Mac.</small></div></div>
      </aside>

      <section className="platform-main">
        <header className="platform-topbar">
          <div><span className="breadcrumb">BITLING AI / {destination.toUpperCase()}</span></div>
          <div className="topbar-status"><StatusPill tone={runtime.activeId ? "good" : "warm"}>{runtime.activeId ? "● COMPANION LIVE" : "○ COMPANION OFF"}</StatusPill><button className="round-button" onClick={() => setDestination("settings")} aria-label="Open settings">⚙</button></div>
        </header>
        {notice && <div className={`notice-bar ${notice.tone}`}><span>{notice.tone === "good" ? "✓" : "!"}</span>{notice.text}<button onClick={() => setNotice(undefined)}>×</button></div>}

        <div className="platform-content">
          {destination === "home" && <HomeView registry={registry} runtime={runtime} selected={selected} active={active} busy={busy} onLaunch={() => activate()} onDeactivate={() => run("deactivate", async () => { setRuntime(await deactivateBitling()); }, "Your Bitling is resting. The menu-bar app stays available.")} onOpenChat={() => invoke("set_chat_visible", { visible: true, focus: true }).catch(() => undefined)} onCreate={() => setDestination("create")} onBitlings={() => setDestination("bitlings")} onSignature={() => run("signature", () => runSignatureAction(), "Signature action started.")} />}
          {destination === "bitlings" && <BitlingsView registry={registry} runtime={runtime} busy={busy} onChoose={choose} onActivate={activate} onNickname={(id, nickname) => run(`nickname-${id}`, async () => setRegistry(await updateNickname(id, nickname)), "Nickname updated.")} onDuplicate={(id) => run(`duplicate-${id}`, async () => { await duplicateBitling(id); }, "Bitling duplicated.")} onDelete={(id) => run(`delete-${id}`, async () => setRegistry(await deleteBitling(id)), "Bitling deleted.")} onCreate={() => setDestination("create")} />}
          {destination === "create" && <CreatorView settings={settings} onInstalled={(launch) => { setNotice({ tone: "good", text: launch ? "Created, installed, and launched through the safe switch path." : "Created and installed in My Bitlings." }); setDestination("bitlings"); }} />}
          {destination === "intelligence" && <IntelligenceView settings={settings} setSettings={setSettings} />}
          {destination === "settings" && <SettingsView settings={settings} setSettings={setSettings} runtime={runtime} onRuntime={setRuntime} />}
        </div>
      </section>
    </main>
  );
}

function HomeView({ registry, runtime, selected, active, busy, onLaunch, onDeactivate, onOpenChat, onCreate, onBitlings, onSignature }: {
  registry: RegistrySnapshot; runtime: RuntimeSnapshot; selected?: BitlingDefinition; active?: BitlingDefinition; busy?: string;
  onLaunch: () => void; onDeactivate: () => void; onOpenChat: () => void; onCreate: () => void; onBitlings: () => void; onSignature: () => void;
}) {
  const featured = active ?? selected;
  return <div className="destination-page home-page">
    <section className="welcome-copy"><span className="section-kicker">GOOD TO SEE YOU</span><h1>Your desktop has<br /><em>company.</em></h1><p>{featured?.nickname} is {active ? "awake and moving with you" : "selected and ready to join you"}. Switch personality, energy, and purpose without spawning another overlay.</p></section>
    <section className="hero-companion-card" style={{ "--card-accent": featured?.manifest.personality.palette[0] } as React.CSSProperties}>
      <div className="hero-card-copy"><div className="live-label"><i />{active ? "ACTIVE NOW" : "SELECTED"}</div><h2>{featured?.nickname}</h2><p>{featured?.manifest.role}</p><div className="trait-row">{featured?.manifest.personality.traits.slice(0, 3).map((trait) => <span key={trait}>{trait}</span>)}</div></div>
      <CompanionVisual definition={featured} />
      <div className="hero-card-actions">
        {active ? <button className="primary-action warm" disabled={busy === "deactivate"} onClick={onDeactivate}>Deactivate</button> : <button className="primary-action" disabled={busy === "launch"} onClick={onLaunch}>{busy === "launch" ? "Launching…" : "Launch on Desktop"}</button>}
        <button className="secondary-action" onClick={onOpenChat}>Open Chat <span>↗</span></button>
        <button className="icon-action" onClick={onSignature} title="Signature action">✦</button>
      </div>
    </section>

    <section className="home-grid">
      <button className="home-tile quick-create" onClick={onCreate}><span className="tile-icon">+</span><div><small>MAKE SOMETHING YOURS</small><h3>Create a Bitling</h3><p>Prompt it, bring pictures, or combine both.</p></div><b>→</b></button>
      <button className="home-tile collection-tile" onClick={onBitlings}><span className="tile-icon">✦</span><div><small>YOUR COLLECTION</small><h3>{registry.bundled.length + registry.user.length} Bitlings</h3><p>{registry.user.length ? `${registry.user.length} made by you` : "The Starter Six are ready"}</p></div><b>→</b></button>
      <div className="home-tile runtime-tile"><span className="tile-icon">◷</span><div><small>LOCAL STATUS</small><h3>{runtime.timer ? formatSeconds(runtime.timer.remainingSeconds) : "All clear"}</h3><p>{runtime.timer?.label ?? runtime.lastLocalStatus}</p></div><StatusPill tone={runtime.timer?.running ? "warm" : "good"}>{runtime.timer?.running ? "RUNNING" : "READY"}</StatusPill></div>
      <div className="home-tile privacy-tile"><span className="tile-icon">⌾</span><div><small>PRIVATE BY DESIGN</small><h3>Your Mac, your Bitlings.</h3><p>Images are sanitized locally. Provider sharing always asks first.</p></div></div>
    </section>
  </div>;
}

function BitlingsView({ registry, runtime, busy, onChoose, onActivate, onNickname, onDuplicate, onDelete, onCreate }: {
  registry: RegistrySnapshot; runtime: RuntimeSnapshot; busy?: string;
  onChoose: (id: string) => void; onActivate: (id?: string) => void; onNickname: (id: string, nickname: string) => void; onDuplicate: (id: string) => void; onDelete: (id: string) => void; onCreate: () => void;
}) {
  return <div className="destination-page library-page">
    <div className="page-heading"><div><span className="section-kicker">COMPANION LIBRARY</span><h1>Meet your Bitlings.</h1><p>Selecting never launches one. You decide when a companion enters the desktop.</p></div><button className="primary-action compact" onClick={onCreate}>+ Create Bitling</button></div>
    <div className="library-section-title"><h2>The Starter Six</h2><span>BUILT IN · V2 ANIMATION</span></div>
    <div className="bitling-grid starter-grid">{registry.bundled.map((entry) => <BitlingCard key={entry.manifest.id} entry={entry} selected={registry.selectedId === entry.manifest.id} active={runtime.activeId === entry.manifest.id} busy={busy} onChoose={onChoose} onActivate={onActivate} onNickname={onNickname} />)}</div>
    <div className="library-section-title my-title"><h2>My Bitlings</h2><span>{registry.user.length} CREATED LOCALLY</span></div>
    {registry.user.length ? <div className="bitling-grid user-grid">{registry.user.map((entry) => <BitlingCard key={entry.manifest.id} entry={entry} selected={registry.selectedId === entry.manifest.id} active={runtime.activeId === entry.manifest.id} busy={busy} onChoose={onChoose} onActivate={onActivate} onNickname={onNickname} onDuplicate={onDuplicate} onDelete={onDelete} />)}</div> : <button className="empty-library" onClick={onCreate}><span>+</span><div><h3>Your first original Bitling starts here.</h3><p>Describe a companion or shape one from up to four pictures.</p></div><b>Start creating →</b></button>}
  </div>;
}

function BitlingCard({ entry, selected, active, busy, onChoose, onActivate, onNickname, onDuplicate, onDelete }: {
  entry: BitlingDefinition; selected: boolean; active: boolean; busy?: string; onChoose: (id: string) => void; onActivate: (id?: string) => void; onNickname: (id: string, nickname: string) => void; onDuplicate?: (id: string) => void; onDelete?: (id: string) => void;
}) {
  const [editing, setEditing] = useState(false);
  const [nickname, setNickname] = useState(entry.nickname);
  const id = entry.manifest.id;
  return <article className={`bitling-card ${selected ? "selected" : ""} ${active ? "active" : ""} ${!entry.valid ? "invalid" : ""}`} style={{ "--card-accent": entry.manifest.personality.palette[0] } as React.CSSProperties}>
    <div className="card-flags">{active && <StatusPill tone="good">● LIVE</StatusPill>}{selected && !active && <StatusPill tone="warm">SELECTED</StatusPill>}{entry.manifest.origin === "user" && <StatusPill>YOURS</StatusPill>}</div>
    <CompanionVisual definition={entry} size="small" />
    <div className="bitling-card-copy">
      {editing ? <form onSubmit={(event) => { event.preventDefault(); onNickname(id, nickname); setEditing(false); }}><input value={nickname} onChange={(event) => setNickname(event.target.value)} maxLength={32} autoFocus /><button>✓</button></form> : <h3 onDoubleClick={() => setEditing(true)}>{entry.nickname}<button onClick={() => setEditing(true)} aria-label="Edit nickname">✎</button></h3>}
      <p>{entry.manifest.role}</p><div className="trait-row">{entry.manifest.personality.traits.slice(0, 2).map((trait) => <span key={trait}>{trait}</span>)}</div>
      {!entry.valid && <small className="pack-error">{entry.issue}</small>}
    </div>
    <div className="bitling-card-actions">
      {!selected && <button disabled={!entry.valid || busy === `select-${id}`} onClick={() => onChoose(id)}>Select</button>}
      {selected && !active && <button className="launch-mini" disabled={!entry.valid || busy === "launch"} onClick={() => onActivate(id)}>Launch</button>}
      {active && <button disabled>On desktop</button>}
      {onDuplicate && <button className="square" onClick={() => onDuplicate(id)} title="Duplicate">⧉</button>}
      {onDelete && <button className="square danger" disabled={active} onClick={() => onDelete(id)} title={active ? "Deactivate before deleting" : "Delete"}>⌫</button>}
    </div>
  </article>;
}

function CreatorView({ settings, onInstalled }: { settings: AppSettings; onInstalled: (launched: boolean) => void }) {
  const [mode, setMode] = useState<CreatorSourceMode>("prompt");
  const [prompt, setPrompt] = useState("A curious little companion who helps me focus, celebrates small wins, and loves warm colors.");
  const [draft, setDraft] = useState<BitlingDraft>(() => draftFromPrompt(prompt, "prompt"));
  const [pictures, setPictures] = useState<CreatorPicture[]>([]);
  const [selectedPicture, setSelectedPicture] = useState(0);
  const [cutout, setCutout] = useState<"transparent" | "circle" | "soft-square">("transparent");
  const [providerAssist, setProviderAssist] = useState<ProviderId | "local">("local");
  const [consented, setConsented] = useState(false);
  const [step, setStep] = useState<"input" | "editor">("input");
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string>();
  const fileRef = useRef<HTMLInputElement>(null);

  useEffect(() => { setDraft((current) => ({ ...draftFromPrompt(prompt, mode), name: current.name, nickname: current.nickname })); }, [mode]);

  async function ingestFiles(files: FileList | null) {
    if (!files) return;
    setError(undefined);
    const remaining = 4 - pictures.length;
    const selected = [...files].slice(0, remaining);
    const output: CreatorPicture[] = [];
    for (const file of selected) {
      try { output.push(await preparePicture(file, cutout)); }
      catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    }
    setPictures((current) => [...current, ...output].slice(0, 4));
  }

  async function prepare() {
    setError(undefined);
    if (!prompt.trim() && mode !== "pictures") { setError("Describe the companion you want to make."); return; }
    if (mode !== "prompt" && !pictures.length) { setError("Add at least one picture."); return; }
    if (providerAssist !== "local" && !consented) { setError("Review and accept the provider-specific sharing consent first."); return; }
    const inferred = draftFromPrompt(prompt, mode);
    const picture = pictures[selectedPicture];
    const next = {
      ...inferred,
      palette: picture?.palette.length >= 3 ? picture.palette : inferred.palette,
      sanitizedImage: picture?.dataUrl,
    };
    setDraft(next); setStep("editor");
  }

  async function create(launch: boolean) {
    setWorking(true); setError(undefined);
    try {
      const prepared = { ...draft, sourceMode: mode, prompt, sanitizedImage: mode === "prompt" ? undefined : pictures[selectedPicture]?.dataUrl };
      await installBitling(prepared, launch);
      onInstalled(launch);
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setWorking(false); }
  }

  const previewDefinition = useMemo<BitlingDefinition>(() => ({
    nickname: draft.nickname, installed: false, valid: true,
    manifest: { manifestVersion: 1, id: "creator-preview", name: draft.name, role: draft.role, origin: "user", renderer: draft.sanitizedImage ? "image-cutout-v1" : "procedural-svg-v1", assets: draft.sanitizedImage ? { portrait: draft.sanitizedImage } : {}, hitbox: { x: 63, y: 128, width: 192, height: 208 }, movement: { style: draft.movement, speed: draft.speed, scale: draft.size }, animations: {}, personality: { traits: draft.personality, greeting: draft.greeting, palette: draft.palette }, signatureAction: { kind: draft.signatureKind, label: draft.signatureLabel }, accessibilityText: `${draft.name} preview`, createdAt: "", updatedAt: "", sourceMode: mode, runtimeVersion: "1.0.0", eyeAnchors: draft.eyeAnchors },
  }), [draft, mode]);

  return <div className="destination-page creator-page">
    <div className="page-heading"><div><span className="section-kicker">BITLING CREATOR</span><h1>{step === "input" ? "Make someone new." : "Give them a life."}</h1><p>{step === "input" ? "Local-first creation from words, pictures, or both. Nothing leaves this Mac without consent." : "Tune the personality, movement, signature, and desktop energy before installing."}</p></div><div className="creator-steps"><span className="done">1</span><i /><span className={step === "editor" ? "done" : ""}>2</span><small>{step === "input" ? "IDEA" : "EDITOR"}</small></div></div>
    {error && <div className="creator-error">! {error}</div>}
    {step === "input" ? <>
      <div className="mode-tabs">{(["prompt", "pictures", "prompt-pictures"] as CreatorSourceMode[]).map((id) => <button key={id} className={mode === id ? "active" : ""} onClick={() => { setMode(id); setConsented(false); }}>{id === "prompt" ? "✎  Prompt" : id === "pictures" ? "▧  Pictures" : "✦  Prompt + pictures"}</button>)}</div>
      <div className="creator-workspace">
        <section className="creator-input-panel">
          {mode !== "pictures" && <label className="big-prompt"><span>DESCRIBE YOUR BITLING</span><textarea value={prompt} onChange={(event) => setPrompt(event.target.value)} maxLength={800} /><small>{prompt.length}/800 · mapped into validated local attributes</small></label>}
          {mode !== "prompt" && <div className="picture-input"><div className="picture-label"><span>ADD 1–4 PICTURES</span><small>PNG · JPEG · WEBP · HEIC on macOS</small></div><button className="drop-zone" onClick={() => fileRef.current?.click()}><b>+</b><strong>Choose pictures</strong><span>20 MB and 40 MP max each</span></button><input ref={fileRef} hidden multiple type="file" accept="image/png,image/jpeg,image/webp,image/heic,image/heif,.heic,.heif" onChange={(event) => void ingestFiles(event.target.files)} />
            {!!pictures.length && <div className="picture-strip">{pictures.map((picture, index) => <button key={picture.id} className={selectedPicture === index ? "active" : ""} onClick={() => setSelectedPicture(index)}><img src={picture.dataUrl} alt="" /><span onClick={(event) => { event.stopPropagation(); setPictures((current) => current.filter((item) => item.id !== picture.id)); }}>×</span></button>)}</div>}
            <div className="cutout-options"><span>CUTOUT</span>{(["transparent", "circle", "soft-square"] as const).map((option) => <button key={option} className={cutout === option ? "active" : ""} onClick={() => setCutout(option)}>{option.replace("-", " ")}</button>)}</div>
          </div>}
          <div className="creation-engine"><div><span>CREATION ENGINE</span><strong>{providerAssist === "local" ? "On-device safe builder" : `${providerAssist.replace("-api", "")} assisted attributes`}</strong><small>Only validated JSON attributes. No model SVG or executable code.</small></div><select value={providerAssist} onChange={(event) => { setProviderAssist(event.target.value as ProviderId | "local"); setConsented(false); }}><option value="local">Local only</option><option value="openai-api">OpenAI</option><option value="anthropic-api">Anthropic</option><option value="gemini-api">Gemini</option></select></div>
          {providerAssist !== "local" && <label className="consent-card"><input type="checkbox" checked={consented} onChange={(event) => setConsented(event.target.checked)} /><span><strong>Share sanitized inputs with {providerAssist.replace("-api", "")}</strong><small>Only re-encoded, resized images and this prompt may be sent. Source paths, metadata, and original files are never shared. CLI/offline stays prompt-only.</small></span></label>}
          <button className="primary-action creator-continue" onClick={() => void prepare()}>Build preview <span>→</span></button>
        </section>
        <section className="creator-live-preview"><span className="section-kicker">LIVE PREVIEW</span><CompanionVisual definition={previewDefinition} /><div className="preview-name"><strong>{draft.nickname}</strong><span>{draft.role}</span></div><div className="preview-behaviors"><span>breathing</span><span>bobbing</span><span>pointer gaze</span><span>speaking</span></div><p>Procedural previews preserve subtle life even before a full sprite pack exists.</p></section>
      </div>
    </> : <div className="editor-layout">
      <section className="editor-preview"><button className="back-link" onClick={() => setStep("input")}>← Back to inputs</button><CompanionVisual definition={previewDefinition} /><div className="preview-name"><strong>{draft.nickname}</strong><span>{draft.role}</span></div><div className="energy-preview"><span>ENERGY PREVIEW</span><div className={`energy-track profile-${draft.activityProfile}`}><i /><i /><i /><b /></div><small>{ACTIVITY_PROFILES.find((profile) => profile.id === draft.activityProfile)?.short}</small></div></section>
      <section className="editor-controls">
        <div className="editor-grid"><label>Name<input value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} /></label><label>Nickname<input value={draft.nickname} onChange={(event) => setDraft({ ...draft, nickname: event.target.value })} /></label><label className="wide">Role<input value={draft.role} onChange={(event) => setDraft({ ...draft, role: event.target.value })} /></label><label className="wide">Personality<input value={draft.personality.join(", ")} onChange={(event) => setDraft({ ...draft, personality: event.target.value.split(",").map((value) => value.trim()).filter(Boolean) })} /></label><label className="wide">Greeting<textarea value={draft.greeting} onChange={(event) => setDraft({ ...draft, greeting: event.target.value })} /></label><label>Movement<select value={draft.movement} onChange={(event) => setDraft({ ...draft, movement: event.target.value })}><option>walk</option><option>hover</option><option>glide</option><option>hop</option></select></label><label>Speed<input type="range" min="120" max="620" value={draft.speed} onChange={(event) => setDraft({ ...draft, speed: Number(event.target.value) })} /><output>{draft.speed}</output></label><label>Size<input type="range" min="0.72" max="1.25" step="0.01" value={draft.size} onChange={(event) => setDraft({ ...draft, size: Number(event.target.value) })} /><output>{draft.size.toFixed(2)}×</output></label><label>Energy<select value={draft.activityProfile} onChange={(event) => setDraft({ ...draft, activityProfile: event.target.value as ActivityProfile })}>{ACTIVITY_PROFILES.map((profile) => <option key={profile.id} value={profile.id}>{profile.name}</option>)}</select></label><label>Signature<select value={draft.signatureKind} onChange={(event) => setDraft({ ...draft, signatureKind: event.target.value as BitlingDraft["signatureKind"] })}>{["timer", "status", "prompt", "launcher", "animation", "custom"].map((kind) => <option key={kind} value={kind}>{kind === "custom" ? "custom special" : kind}</option>)}</select></label><label>Action label<input value={draft.signatureLabel} onChange={(event) => setDraft({ ...draft, signatureLabel: event.target.value })} /><small className="signature-help">Runs with ⌘ ⇧ T for the active Bitling.</small></label></div>
        {draft.sanitizedImage && <div className="eye-anchor-editor"><div><span>OPTIONAL BLINK ANCHORS</span><small>Manual normalized eye points — no face recognition is used.</small></div><label><input type="checkbox" checked={Boolean(draft.eyeAnchors)} onChange={(event) => setDraft({ ...draft, eyeAnchors: event.target.checked ? { left: { x: 0.4, y: 0.42 }, right: { x: 0.6, y: 0.42 } } : undefined })} /> Enable blinking</label>{draft.eyeAnchors && <div className="anchor-grid"><label>Left X<input type="range" min="0.05" max="0.9" step="0.01" value={draft.eyeAnchors.left.x} onChange={(event) => setDraft({ ...draft, eyeAnchors: { ...draft.eyeAnchors!, left: { ...draft.eyeAnchors!.left, x: Number(event.target.value) } } })} /></label><label>Left Y<input type="range" min="0.05" max="0.95" step="0.01" value={draft.eyeAnchors.left.y} onChange={(event) => setDraft({ ...draft, eyeAnchors: { ...draft.eyeAnchors!, left: { ...draft.eyeAnchors!.left, y: Number(event.target.value) } } })} /></label><label>Right X<input type="range" min="0.1" max="0.95" step="0.01" value={draft.eyeAnchors.right.x} onChange={(event) => setDraft({ ...draft, eyeAnchors: { ...draft.eyeAnchors!, right: { ...draft.eyeAnchors!.right, x: Number(event.target.value) } } })} /></label><label>Right Y<input type="range" min="0.05" max="0.95" step="0.01" value={draft.eyeAnchors.right.y} onChange={(event) => setDraft({ ...draft, eyeAnchors: { ...draft.eyeAnchors!, right: { ...draft.eyeAnchors!.right, y: Number(event.target.value) } } })} /></label></div>}</div>}
        <div className="palette-editor"><span>PALETTE</span>{draft.palette.map((color, index) => <input key={`${index}-${color}`} type="color" value={color} onChange={(event) => setDraft({ ...draft, palette: draft.palette.map((value, item) => item === index ? event.target.value : value) })} />)}<label><input type="checkbox" checked={draft.sound} onChange={(event) => setDraft({ ...draft, sound: event.target.checked })} /> Sound cues</label></div>
        <div className="install-actions"><button className="secondary-action" disabled={working} onClick={() => void create(false)}>Create & install</button><button className="primary-action" disabled={working} onClick={() => void create(true)}>{working ? "Installing safely…" : "Create & launch"} <span>→</span></button></div>
      </section>
    </div>}
  </div>;
}

async function preparePicture(file: File, cutout: "transparent" | "circle" | "soft-square"): Promise<CreatorPicture> {
  if (file.size > 20 * 1024 * 1024) throw new Error(`${file.name} is larger than 20 MB.`);
  const allowed = ["image/png", "image/jpeg", "image/webp", "image/heic", "image/heif"];
  if (!allowed.includes(file.type) && !/\.(png|jpe?g|webp|heic|heif)$/i.test(file.name)) throw new Error(`${file.name} is not a supported picture.`);
  const isHeic = /\.(heic|heif)$/i.test(file.name) || ["image/heic", "image/heif"].includes(file.type);
  let preparedSource: Blob = file;
  if (isHeic && (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__) {
    const raw = await readPictureDataUrl(file);
    const mime = /\.heif$/i.test(file.name) || file.type === "image/heif" ? "image/heif" : "image/heic";
    const normalized = raw.replace(/^data:[^;]*;base64,/, `data:${mime};base64,`);
    const converted = await invoke<string>("convert_heic_image", { dataUrl: normalized });
    preparedSource = await fetch(converted).then((response) => response.blob());
  }
  let bitmap: ImageBitmap;
  try { bitmap = await createImageBitmap(preparedSource); }
  catch { throw new Error(`${file.name} could not be decoded. HEIC conversion is available in the packaged macOS app.`); }
  if (bitmap.width * bitmap.height > 40_000_000) { bitmap.close(); throw new Error(`${file.name} is larger than 40 megapixels.`); }
  const scale = Math.min(1, 2048 / Math.max(bitmap.width, bitmap.height));
  const width = Math.max(1, Math.round(bitmap.width * scale));
  const height = Math.max(1, Math.round(bitmap.height * scale));
  const canvas = document.createElement("canvas"); canvas.width = width; canvas.height = height;
  const context = canvas.getContext("2d", { alpha: true });
  if (!context) throw new Error("Picture preparation is unavailable.");
  if (cutout !== "transparent") {
    context.beginPath();
    if (cutout === "circle") context.ellipse(width / 2, height / 2, width / 2, height / 2, 0, 0, Math.PI * 2);
    else context.roundRect(0, 0, width, height, Math.min(width, height) * 0.16);
    context.clip();
  }
  context.drawImage(bitmap, 0, 0, width, height); bitmap.close();
  const palette = paletteFromPixels(context.getImageData(0, 0, width, height).data, width, height, 4);
  const dataUrl = canvas.toDataURL("image/png");
  return { id: crypto.randomUUID(), name: file.name, mime: "image/png", width, height, size: Math.round(dataUrl.length * 0.75), dataUrl, palette };
}

function readPictureDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => typeof reader.result === "string" ? resolve(reader.result) : reject(new Error("Picture could not be read."));
    reader.onerror = () => reject(new Error("Picture could not be read."));
    reader.readAsDataURL(file);
  });
}

function IntelligenceView({ settings, setSettings }: { settings: AppSettings; setSettings: React.Dispatch<React.SetStateAction<AppSettings>> }) {
  const [statuses, setStatuses] = useState<ProviderStatus[]>([]);
  const [key, setKey] = useState("");
  const [message, setMessage] = useState<string>();
  useEffect(() => { getProviderStatuses({ "codex-cli": settings.codexCliPath, "claude-cli": settings.claudeCliPath }).then(setStatuses); }, [settings.codexCliPath, settings.claudeCliPath]);
  const providers: { id: ProviderId; name: string; note: string }[] = [
    { id: "local-slm", name: "On-device Brain", note: "Qwen2.5-Coder 1.5B · offline · Metal" }, { id: "openai-api", name: "OpenAI", note: "API key · optional creator consent" }, { id: "anthropic-api", name: "Anthropic", note: "API key · optional creator consent" }, { id: "gemini-api", name: "Gemini", note: "API key · optional creator consent" }, { id: "codex-cli", name: "Codex CLI", note: "Prompt/chat only · offline creator remains local" }, { id: "claude-cli", name: "Claude CLI", note: "Prompt/chat only · offline creator remains local" }, { id: "openai-compatible", name: "Compatible API", note: "Custom endpoint" },
  ];
  const secretName = settings.provider === "anthropic-api" ? "anthropic-api-key" : settings.provider === "gemini-api" ? "gemini-api-key" : settings.provider === "openai-compatible" ? "compatible-api-key" : "openai-api-key";
  return <div className="destination-page intelligence-page"><div className="page-heading"><div><span className="section-kicker">INTELLIGENCE</span><h1>Choose how they think.</h1><p>Companion behavior is local. Connect intelligence only when you want conversation or provider-assisted attributes.</p></div><StatusPill tone="good">KEYCHAIN PROTECTED</StatusPill></div>
    <div className="intelligence-layout"><section className="provider-list">{providers.map((provider) => { const status = statuses.find((item) => item.id === provider.id); return <button key={provider.id} className={settings.provider === provider.id ? "active" : ""} onClick={() => setSettings((current) => ({ ...current, provider: provider.id, model: provider.id === "local-slm" ? "qwen2.5-coder-1.5b-instruct-q4_k_m" : current.model, baseUrl: provider.id === "openai-compatible" ? current.baseUrl : "", secretName: provider.id === "anthropic-api" ? "anthropic-api-key" : provider.id === "gemini-api" ? "gemini-api-key" : provider.id === "openai-compatible" ? "compatible-api-key" : "openai-api-key" }))}><i className={`provider-glyph provider-${provider.id}`}>{provider.name.slice(0, 1)}</i><span><strong>{provider.name}</strong><small>{provider.note}</small></span><StatusPill tone={status?.state === "ready" ? "good" : status?.state === "error" ? "bad" : "warm"}>{status?.state ?? "CHECK"}</StatusPill></button>; })}</section>
      <section className="provider-detail"><span className="section-kicker">ACTIVE ADAPTER</span><h2>{providers.find((provider) => provider.id === settings.provider)?.name}</h2><label>Model<input value={settings.model} readOnly={settings.provider === "local-slm"} onChange={(event) => setSettings((current) => ({ ...current, model: event.target.value }))} /></label>{settings.provider === "local-slm" ? <><p className="provider-explainer">Private on-device Qwen2.5-Coder 1.5B (Q4_K_M) using Apple Silicon Metal. About 1.1 GB disk space and several GB of memory are required; prompts never use network, shell, filesystem, or tools.</p><label>Enable local brain<input type="checkbox" checked={settings.localBrainEnabled} onChange={(event) => setSettings((current) => ({ ...current, localBrainEnabled: event.target.checked }))} /></label></> : <label>Endpoint<input value={settings.baseUrl} onChange={(event) => setSettings((current) => ({ ...current, baseUrl: event.target.value }))} placeholder="Provider default" /></label>}{settings.provider.includes("api") || settings.provider === "openai-compatible" ? <><label>API key<input type="password" value={key} onChange={(event) => setKey(event.target.value)} placeholder="Saved to Keychain, never localStorage" /></label><button className="primary-action compact" onClick={() => void saveSecret(secretName, key).then(() => { setKey(""); setMessage("Saved securely in Keychain."); })}>Save key</button></> : settings.provider !== "local-slm" ? <p className="provider-explainer">Use the official authenticated CLI. Bitling AI never reads or stores its account credential.</p> : null}<button className="secondary-action full" disabled={settings.provider === "local-slm" && !settings.localBrainEnabled} onClick={() => void invoke<string>("test_provider", { request: { provider: settings.provider, secretName, baseUrl: settings.baseUrl || undefined, cliPath: settings.provider === "codex-cli" ? settings.codexCliPath : settings.claudeCliPath } }).then(setMessage).catch((error) => setMessage(String(error)))}>{settings.provider === "local-slm" ? "Check local brain" : "Test connection"}</button>{message && <div className="provider-message">{message}</div>}<div className="privacy-box"><span>⌾</span><p><strong>Provider boundary</strong>Prompts and sanitized pictures cross this boundary only after explicit consent. Source paths, credentials, and original image bytes do not.</p></div></section>
    </div>
  </div>;
}

function SettingsView({ settings, setSettings, runtime, onRuntime }: { settings: AppSettings; setSettings: React.Dispatch<React.SetStateAction<AppSettings>>; runtime: RuntimeSnapshot; onRuntime: (runtime: RuntimeSnapshot) => void }) {
  async function profile(profile: ActivityProfile) { onRuntime(await setActivityProfile(profile)); setSettings((current) => ({ ...current, activityProfile: profile })); }
  async function preference(values: Partial<Pick<RuntimeSnapshot, "soundEnabled" | "quietMode" | "reducedMotion" | "followForegroundDisplay">>) { onRuntime(await updateRuntimePreferences(values)); setSettings((current) => ({ ...current, ...values })); }
  return <div className="destination-page settings-page"><div className="page-heading"><div><span className="section-kicker">SETTINGS</span><h1>Set the rhythm.</h1><p>All three energy modes stay in the product and apply immediately—no restart, no new companion process.</p></div><StatusPill tone={runtime.reducedMotion ? "warm" : "good"}>{runtime.reducedMotion ? "REDUCED MOTION OVERRIDE" : "LIVE SETTINGS"}</StatusPill></div>
    <section className="settings-section"><div className="settings-section-heading"><div><h2>Energy mode</h2><p>Controls autonomous life. Direct actions, timers, and provider reactions always have priority.</p></div><span>GLOBAL</span></div><div className="profile-grid">{ACTIVITY_PROFILES.map((item) => <button key={item.id} className={runtime.activityProfile === item.id ? "active" : ""} onClick={() => void profile(item.id)}><div className={`profile-illustration ${item.id}`}><i /><i /><i /><b /></div><span>{runtime.activityProfile === item.id ? "✓ ACTIVE" : "SELECT"}</span><h3>{item.name}</h3><strong>{item.short}</strong><p>{item.detail}</p></button>)}</div></section>
    <section className="settings-columns"><div className="settings-section"><div className="settings-section-heading"><div><h2>Companion life</h2><p>Changes apply to the one active pet surface.</p></div></div><Toggle label="Sound cues" detail="Original companion sounds; quiet mode can suppress them." checked={runtime.soundEnabled} onChange={(value) => void preference({ soundEnabled: value })} /><Toggle label="Quiet mode" detail="Suppress proactive speech and non-essential sound." checked={runtime.quietMode} onChange={(value) => void preference({ quietMode: value })} /><Toggle label="Reduced Motion" detail="Disables roaming, chasing, springs, and large transforms." checked={runtime.reducedMotion} onChange={(value) => void preference({ reducedMotion: value })} /><Toggle label="Follow foreground display" detail="Move only after the active display change is stable." checked={runtime.followForegroundDisplay} onChange={(value) => void preference({ followForegroundDisplay: value })} /></div>
      <div className="settings-section"><div className="settings-section-heading"><div><h2>Safety & storage</h2><p>Stored under Library/Application Support/Bitling AI.</p></div></div><div className="setting-readout"><span>ACTIVE PROFILE</span><strong>{ACTIVITY_PROFILES.find((item) => item.id === runtime.activityProfile)?.name}</strong></div><div className="setting-readout"><span>CURRENT DISPLAY</span><strong>{runtime.currentDisplay}</strong></div><div className="setting-readout"><span>LAST LOCAL STATUS</span><strong>{runtime.lastLocalStatus}</strong></div><Toggle label="Keep source images" detail="Off by default. Only sanitized copies can be retained." checked={settings.keepSourceImages} onChange={(value) => setSettings((current) => ({ ...current, keepSourceImages: value }))} /></div></section>
    <section className="shortcut-strip"><div><span>⌘ ⇧ SPACE</span><small>Show / hide</small></div><div><span>⌘ ⇧ Z</span><small>Hidden controls</small></div><div><span>⌘ ⇧ X</span><small>Chat</small></div><div><span>⌘ ⇧ T</span><small>Signature / custom special</small></div><div><span>⌘ ⇧ S</span><small>Pause / resume</small></div><p>W/A/S/D works only while the unlocked pet is focused.</p></section>
    <section className="quit-system"><div><span className="section-kicker">COMPLETE SHUTDOWN</span><h2>Quit Bitling AI and every pet.</h2><p>Stops chat, timers, shortcuts, provider activity, and all companion windows while preserving your packs and settings.</p></div><button onClick={() => void shutdownApp()}>Quit Bitling AI &amp; Pets</button></section>
  </div>;
}

function Toggle({ label, detail, checked, onChange }: { label: string; detail: string; checked: boolean; onChange: (value: boolean) => void }) {
  return <label className="setting-toggle"><span><strong>{label}</strong><small>{detail}</small></span><input type="checkbox" checked={checked} onChange={(event) => onChange(event.target.checked)} /><i /></label>;
}
