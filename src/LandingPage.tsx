import { useEffect, useMemo, useState } from "react";
import type { CSSProperties } from "react";

type BitlingId = "atlas" | "miso" | "byte" | "orbit" | "ember";
type DemoMode = "hello" | "focus" | "find" | "status" | "spark";
type PlanId = "launch" | "studio";

type Bitling = {
  id: BitlingId;
  name: string;
  role: string;
  headline: string;
  description: string;
  greeting: string;
  accent: string;
  soft: string;
  number: string;
};

const BITLINGS: Bitling[] = [
  { id: "atlas", name: "Atlas", role: "Systems guardian", headline: "Keeps the mission moving.", description: "A capable desktop guardian with quick controls, live AI reactions, and one very satisfying transformation.", greeting: "Atlas online. What are we building?", accent: "#e45645", soft: "#ffe0d7", number: "01" },
  { id: "miso", name: "Miso", role: "Focus companion", headline: "Makes focus feel less lonely.", description: "Starts gentle focus curls, stays quiet when you need it, and celebrates the small wins that usually go unnoticed.", greeting: "I saved you a quiet place to focus.", accent: "#e99a61", soft: "#ffecd5", number: "02" },
  { id: "byte", name: "Byte", role: "Finder fox", headline: "Sniffs out the loose threads.", description: "A quick, bright companion for finding files, launching tools, and turning fuzzy requests into useful next steps.", greeting: "Point me at the thing you lost.", accent: "#b95834", soft: "#f9d7bd", number: "03" },
  { id: "orbit", name: "Orbit", role: "Runtime drone", headline: "Calm eyes on every signal.", description: "Surfaces status without noise, keeps track of the runtime, and gives your desktop a quiet operational pulse.", greeting: "All systems visible. Nothing hidden.", accent: "#4e9cad", soft: "#d8f2f0", number: "04" },
  { id: "ember", name: "Ember", role: "Creative spark", headline: "Turns stuck into a small spark.", description: "A warm creative sidekick for strange ideas, bright breaks, and getting the first imperfect version into the world.", greeting: "Let us make one small bright thing.", accent: "#d94c3f", soft: "#f7d6ce", number: "05" },
];

const DEMO_COPY: Record<DemoMode, { label: string; line: (pet: Bitling) => string; row: number; frames: number }> = {
  hello: { label: "Say hello", line: (pet) => pet.greeting, row: 3, frames: 4 },
  focus: { label: "Start focus", line: (pet) => pet.id === "miso" ? "25 quiet minutes. I’ll keep your place." : "Focus mode is on. One thing at a time.", row: 6, frames: 6 },
  find: { label: "Find a file", line: () => "I found 3 likely matches. The newest one is ready.", row: 7, frames: 6 },
  status: { label: "Check status", line: () => "Local runtime is calm. No action needed.", row: 8, frames: 6 },
  spark: { label: "Spark an idea", line: (pet) => pet.id === "ember" ? "Tiny idea: make the empty state feel alive." : "Here’s a bright first step. Keep it small.", row: 4, frames: 5 },
};

const PLANS = {
  launch: { name: "Launch Edition", price: "$29", note: "one-time · early access", detail: "The complete Bitling desktop experience for one Mac.", features: ["The Starter Six", "Bring your own AI provider", "Local creator tools", "Lifetime Launch Edition updates"] },
  studio: { name: "Studio Edition", price: "$59", note: "one-time · early access", detail: "For people who want to build a whole little world.", features: ["Everything in Launch", "Unlimited custom Bitlings", "Prompt + picture creation", "Priority access to new creator tools"] },
} satisfies Record<PlanId, { name: string; price: string; note: string; detail: string; features: string[] }>;

function Sprite({ id, row = 0, frame = 0, className = "" }: { id: BitlingId; row?: number; frame?: number; className?: string }) {
  return <div
    className={`lp-sprite ${className}`}
    style={{
      "--sprite-url": `url(/pets/${id}/spritesheet.webp)`,
      "--sprite-x": `${frame * -192}px`,
      "--sprite-y": `${row * -208}px`,
    } as CSSProperties}
    role="img"
    aria-label={`${id} animated desktop companion`}
  />;
}

function Mark({ small = false }: { small?: boolean }) {
  return <span className={`lp-mark ${small ? "small" : ""}`}><img src="/brand/bitling-ai-mark.png" alt="" /><b>BITLING</b><i>AI</i></span>;
}

function ArrowIcon() {
  return <span aria-hidden="true">↗</span>;
}

export default function LandingPage() {
  const [selectedId, setSelectedId] = useState<BitlingId>("ember");
  const [demoMode, setDemoMode] = useState<DemoMode>("hello");
  const [frame, setFrame] = useState(0);
  const [energy, setEnergy] = useState("Playful");
  const [brain, setBrain] = useState("Local only");
  const [creation, setCreation] = useState("Starter Six");
  const [checkoutPlan, setCheckoutPlan] = useState<PlanId | null>(null);
  const [email, setEmail] = useState("");
  const [checkoutError, setCheckoutError] = useState("");
  const [purchaseComplete, setPurchaseComplete] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);

  const selected = BITLINGS.find((pet) => pet.id === selectedId) ?? BITLINGS[0];
  const demo = DEMO_COPY[demoMode];
  const selectedPlan = checkoutPlan ? PLANS[checkoutPlan] : null;
  const checkoutUrls: Record<PlanId, string> = {
    launch: import.meta.env.VITE_CHECKOUT_URL_LAUNCH ?? "",
    studio: import.meta.env.VITE_CHECKOUT_URL_STUDIO ?? "",
  };
  const downloadUrl = import.meta.env.VITE_MAC_DOWNLOAD_URL ?? "";

  useEffect(() => {
    const timer = window.setInterval(() => setFrame((value) => (value + 1) % demo.frames), demoMode === "focus" ? 145 : 105);
    return () => window.clearInterval(timer);
  }, [demo.frames, demoMode]);

  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    if (params.get("checkout") === "success") {
      const plan = params.get("plan") === "studio" ? "studio" : "launch";
      setCheckoutPlan(plan);
      setPurchaseComplete(true);
    }
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") { setCheckoutPlan(null); setPurchaseComplete(false); setMenuOpen(false); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const setupLine = useMemo(() => {
    const source = brain === "Local only" ? "private local tools" : brain;
    return `${selected.name} · ${energy.toLowerCase()} energy · ${source}`;
  }, [brain, energy, selected.name]);

  function choosePet(id: BitlingId) {
    setSelectedId(id);
    setDemoMode("hello");
    setFrame(0);
  }

  function openCheckout(plan: PlanId) {
    setCheckoutPlan(plan);
    setPurchaseComplete(false);
    setCheckoutError("");
  }

  function continueCheckout() {
    if (!email.trim() || !email.includes("@")) {
      setCheckoutError("Add the email where you want your receipt and download link.");
      return;
    }
    if (!checkoutPlan) return;
    const checkoutUrl = checkoutUrls[checkoutPlan];
    if (checkoutUrl) {
      const url = new URL(checkoutUrl, window.location.href);
      url.searchParams.set("prefilled_email", email.trim());
      window.location.assign(url.toString());
      return;
    }
    setPurchaseComplete(true);
  }

  function scrollTo(id: string) {
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
    setMenuOpen(false);
  }

  return <main className="landing-shell">
    <nav className="lp-nav" aria-label="Primary navigation">
      <button className="lp-logo-button" onClick={() => window.scrollTo({ top: 0, behavior: "smooth" })} aria-label="Bitling AI home"><Mark /></button>
      <button className="lp-menu-toggle" onClick={() => setMenuOpen((value) => !value)} aria-expanded={menuOpen} aria-label="Toggle menu">{menuOpen ? "×" : "☰"}</button>
      <div className={menuOpen ? "lp-nav-links open" : "lp-nav-links"}>
        <button onClick={() => scrollTo("meet")}>Meet them</button>
        <button onClick={() => scrollTo("how")}>How it works</button>
        <button onClick={() => scrollTo("pricing")}>Pricing</button>
      </div>
      <button className="lp-nav-cta" onClick={() => openCheckout("launch")}>Get Bitling <ArrowIcon /></button>
    </nav>

    <section className="lp-hero" aria-labelledby="hero-heading">
      <div className="lp-orb orb-one" /><div className="lp-orb orb-two" />
      <div className="lp-hero-copy">
        <div className="lp-eyebrow"><span>●</span> NATIVE MACOS COMPANIONS · EARLY ACCESS</div>
        <h1 id="hero-heading">AI that refuses<br />to live in <em>a tab.</em></h1>
        <p>Meet the tiny, lively companions that roam your desktop, react to your work, and make the day feel a little less mechanical.</p>
        <div className="lp-hero-actions">
          <button className="lp-primary" onClick={() => openCheckout("launch")}><span>Get Bitling</span><b>$29 one-time</b><ArrowIcon /></button>
          <button className="lp-text-link" onClick={() => scrollTo("playground")}><i>▶</i> Play with one first</button>
        </div>
        <div className="lp-trust-row"><span>⌘ Native Mac app</span><span>⌾ Private by design</span><span>∞ Bring your own AI</span></div>
      </div>

      <div className="lp-hero-visual" id="playground">
        <div className="lp-window-shadow" />
        <div className="lp-demo-window" style={{ "--pet-accent": selected.accent, "--pet-soft": selected.soft } as CSSProperties}>
          <header><span><i className="red" /><i className="amber" /><i className="green" /></span><b>YOUR DESKTOP · LIVE PREVIEW</b><small>09:41</small></header>
          <div className="lp-demo-grid">
            <aside>
              <small>CHOOSE YOUR SIDEKICK</small>
              {BITLINGS.map((pet) => <button key={pet.id} className={pet.id === selectedId ? "active" : ""} onClick={() => choosePet(pet.id)}>
                <Sprite id={pet.id} className="tiny" />
                <span><b>{pet.name}</b><small>{pet.role}</small></span><i>●</i>
              </button>)}
            </aside>
            <div className="lp-desktop-stage">
              <div className="lp-stage-note"><span>TRY IT</span> Click an action below</div>
              <div className="lp-speech" key={`${selectedId}-${demoMode}`}><small>{selected.name.toUpperCase()}</small>{demo.line(selected)}</div>
              <div className={`lp-pet-wrap mode-${demoMode}`}><span className="lp-pet-glow" /><Sprite id={selectedId} row={demo.row} frame={frame} className="hero-pet" /></div>
              <div className="lp-demo-status"><span><i /> {demoMode === "focus" ? "FOCUS · 24:38" : `${energy.toUpperCase()} · ONLINE`}</span><b>{selected.role}</b></div>
            </div>
          </div>
          <footer>{(Object.keys(DEMO_COPY) as DemoMode[]).map((mode) => <button key={mode} className={demoMode === mode ? "active" : ""} onClick={() => { setDemoMode(mode); setFrame(0); }}><span>{mode === "hello" ? "✦" : mode === "focus" ? "◷" : mode === "find" ? "⌕" : mode === "status" ? "◉" : "✺"}</span>{DEMO_COPY[mode].label}</button>)}</footer>
        </div>
        <div className="lp-floating-tag tag-one">REACTS TO YOU <span>↘</span></div>
        <div className="lp-floating-tag tag-two"><span>✦</span> FIVE PERSONALITIES</div>
      </div>
    </section>

    <section className="lp-marquee" aria-label="Product highlights"><div>ROAMS YOUR DESKTOP <i>✦</i> FOCUSES WITH YOU <i>✦</i> REACTS TO REAL WORK <i>✦</i> CREATES FROM YOUR IDEAS <i>✦</i> STAYS OUT OF THE WAY <i>✦</i></div></section>

    <section className="lp-meet" id="meet">
      <header className="lp-section-heading"><span>01 / THE STARTER SIX</span><h2>Not assistants.<br /><em>Personalities.</em></h2><p>Each Bitling has a role, a rhythm, and a signature move. Pick the energy your desktop has been missing.</p></header>
      <div className="lp-character-strip">
        {BITLINGS.map((pet) => <article key={pet.id} className={selectedId === pet.id ? "selected" : ""} style={{ "--card-accent": pet.accent, "--card-soft": pet.soft } as CSSProperties} onMouseEnter={() => choosePet(pet.id)}>
          <div className="lp-card-top"><span>{pet.number}</span><small>{pet.role.toUpperCase()}</small></div>
          <div className="lp-card-pet"><div className="lp-card-halo" /><Sprite id={pet.id} className="card-pet" /></div>
          <div className="lp-card-copy"><h3>{pet.name}</h3><b>{pet.headline}</b><p>{pet.description}</p><button onClick={() => { choosePet(pet.id); scrollTo("playground"); }}>Try {pet.name} <ArrowIcon /></button></div>
        </article>)}
      </div>
    </section>

    <section className="lp-story" id="how">
      <div className="lp-story-copy"><span>02 / MORE ALIVE, LESS APP</span><h2>Your desktop has<br />enough <em>software.</em></h2><p>Bitling lives at the edge of your work. It can wander, watch, focus, chat, and react—without turning your screen into another dashboard.</p>
        <div className="lp-story-points"><div><b>01</b><span><strong>Quietly present</strong><small>Moves and reacts without stealing focus.</small></span></div><div><b>02</b><span><strong>Useful on command</strong><small>Chat, focus, find, check status, or spark an idea.</small></span></div><div><b>03</b><span><strong>Yours to shape</strong><small>Create a new companion from a prompt or pictures.</small></span></div></div>
      </div>
      <div className="lp-story-visual">
        <div className="lp-workspace-card card-main"><div className="lp-fake-toolbar"><span /><span /><span /></div><small>PROJECT / TODAY</small><h3>One clear thing at a time.</h3><div className="lp-fake-lines"><i /><i /><i /></div><button>Continue working <span>→</span></button></div>
        <div className="lp-workspace-card card-chat"><small>MISO LINK</small><p>“I’ll hold the quiet while you finish this.”</p><span>● FOCUS · 18:42</span></div>
        <div className="lp-workspace-pet"><div className="lp-mini-speech">Still with you.</div><Sprite id="miso" row={6} frame={frame % 6} className="story-pet" /></div>
        <div className="lp-cursor-note">NO FOCUS STEALING <span>↙</span></div>
      </div>
    </section>

    <section className="lp-onboard">
      <div className="lp-onboard-header"><span>03 / MAKE IT YOURS</span><h2>Build your first<br />Bitling in <em>60 seconds.</em></h2><p>Try the setup. Your choices update the companion card live.</p></div>
      <div className="lp-setup-lab">
        <div className="lp-setup-controls">
          <fieldset><legend><b>01</b> Choose your companion</legend><div className="lp-choice-row pets">{BITLINGS.map((pet) => <button key={pet.id} className={selectedId === pet.id ? "active" : ""} onClick={() => choosePet(pet.id)}><Sprite id={pet.id} className="micro" /><span>{pet.name}</span></button>)}</div></fieldset>
          <fieldset><legend><b>02</b> Set the energy</legend><div className="lp-choice-row">{["Calm", "Playful", "Highly active"].map((value) => <button key={value} className={energy === value ? "active" : ""} onClick={() => setEnergy(value)}>{value}</button>)}</div></fieldset>
          <fieldset><legend><b>03</b> Choose the brain</legend><div className="lp-choice-row">{["Local only", "OpenAI", "Claude", "Gemini"].map((value) => <button key={value} className={brain === value ? "active" : ""} onClick={() => setBrain(value)}>{value}</button>)}</div></fieldset>
          <fieldset><legend><b>04</b> Start from</legend><div className="lp-choice-row">{["Starter Six", "A prompt", "My pictures"].map((value) => <button key={value} className={creation === value ? "active" : ""} onClick={() => setCreation(value)}>{value}</button>)}</div></fieldset>
        </div>
        <div className="lp-setup-result" style={{ "--pet-accent": selected.accent, "--pet-soft": selected.soft } as CSSProperties}>
          <span className="lp-result-kicker">YOUR BITLING / READY</span><div className="lp-result-pet"><div className="lp-result-ring" /><Sprite id={selected.id} row={3} frame={frame % 4} className="result-pet" /></div>
          <h3>{selected.name}</h3><p>{selected.role}</p><div className="lp-config-line">{setupLine}</div><div className="lp-config-meta"><span>STARTING FROM</span><b>{creation}</b></div>
          <button onClick={() => openCheckout("launch")}>Take {selected.name} home <ArrowIcon /></button>
        </div>
      </div>
    </section>

    <section className="lp-privacy">
      <div className="lp-privacy-mark"><span>⌾</span><i /></div>
      <div><span>04 / PRIVATE BY DESIGN</span><h2>Your companion.<br /><em>Your keys. Your Mac.</em></h2></div>
      <div className="lp-privacy-copy"><p>Bitling keeps credentials in your system keychain, strips metadata from pictures, and lets you decide when anything reaches an AI provider.</p><div><span>KEYCHAIN STORAGE</span><span>LOCAL CREATION</span><span>OPT-IN CLOUD</span><span>NO HIDDEN SHARING</span></div></div>
    </section>

    <section className="lp-pricing" id="pricing">
      <header className="lp-section-heading centered"><span>05 / FOUNDING ACCESS</span><h2>Bring one home.<br /><em>Keep it.</em></h2><p>One payment. No monthly subscription for the app. Your AI provider usage stays yours.</p></header>
      <div className="lp-price-grid">
        {(Object.keys(PLANS) as PlanId[]).map((id) => { const plan = PLANS[id]; return <article key={id} className={id === "studio" ? "featured" : ""}>
          {id === "studio" && <div className="lp-popular">FOR MAKERS</div>}<span>{id === "launch" ? "THE ORIGINALS" : "THE CREATOR KIT"}</span><h3>{plan.name}</h3><p>{plan.detail}</p><div className="lp-price"><b>{plan.price}</b><small>{plan.note}</small></div><ul>{plan.features.map((feature) => <li key={feature}><i>✓</i>{feature}</li>)}</ul><button onClick={() => openCheckout(id)}>Choose {plan.name} <ArrowIcon /></button>
        </article>; })}
      </div>
      <div className="lp-pricing-note"><span>⌘ Apple silicon Mac</span><span>Bring your own provider key</span><span>Early-access build</span><span>Secure gateway handoff</span></div>
    </section>

    <section className="lp-faq">
      <header><span>THE SMALL PRINT,<br />IN HUMAN WORDS.</span><h2>Questions,<br /><em>answered.</em></h2></header>
      <div>
        <details open><summary>Is Bitling another chatbot?<span>+</span></summary><p>No. Chat is one small part. Bitlings are native animated companions with movement, personalities, focus and status actions, creation tools, and reactions that live on the desktop.</p></details>
        <details><summary>Do I need an AI subscription?<span>+</span></summary><p>No provider is required for local companion features. For AI chat, connect a supported API or an officially authenticated Codex or Claude CLI.</p></details>
        <details><summary>Does it read everything on my screen?<span>+</span></summary><p>No. Bitling does not silently capture your screen. Cloud picture processing is opt-in, and provider sharing asks for consent.</p></details>
        <details><summary>What Mac does it support?<span>+</span></summary><p>The current early-access download is built for Apple silicon Macs. Broader platform support can follow the launch release.</p></details>
      </div>
    </section>

    <section className="lp-final-cta">
      <div className="lp-final-pets">{BITLINGS.map((pet, index) => <div key={pet.id} style={{ "--pet-index": index } as CSSProperties}><Sprite id={pet.id} row={index % 2 ? 3 : 0} frame={frame % (index % 2 ? 4 : 6)} className="final-pet" /></div>)}</div>
      <span>YOUR DESKTOP IS ABOUT TO GET A LOT MORE ALIVE.</span><h2>Who are you<br />bringing <em>home?</em></h2><button onClick={() => openCheckout("launch")}>Get Bitling for Mac <b>$29</b><ArrowIcon /></button><small>Early access · one-time license · Apple silicon</small>
    </section>

    <footer className="lp-footer"><Mark small /><p>Small companions for big days.</p><div><button onClick={() => scrollTo("meet")}>Characters</button><button onClick={() => scrollTo("pricing")}>Pricing</button><a href="mailto:hello@bitling.ai">Contact</a></div><small>© 2026 Bitling AI</small></footer>

    {checkoutPlan && <div className="lp-modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) setCheckoutPlan(null); }}>
      <section className="lp-checkout-modal" role="dialog" aria-modal="true" aria-labelledby="checkout-title">
        <button className="lp-modal-close" onClick={() => { setCheckoutPlan(null); setPurchaseComplete(false); }} aria-label="Close checkout">×</button>
        {!purchaseComplete ? <>
          <div className="lp-checkout-brand"><Mark small /><span>SECURE CHECKOUT</span></div>
          <div className="lp-checkout-pet"><Sprite id={selected.id} row={3} frame={frame % 4} className="checkout-pet" /><span>{selected.name} packed a tiny bag.</span></div>
          <h2 id="checkout-title">Bring the little one home.</h2><p>Your receipt, license, and private download link will go to this email.</p>
          <label>Email for delivery<input type="email" value={email} onChange={(event) => { setEmail(event.target.value); setCheckoutError(""); }} placeholder="you@example.com" autoFocus /></label>
          {checkoutError && <div className="lp-checkout-error" role="alert">{checkoutError}</div>}
          <div className="lp-order"><span><b>{selectedPlan?.name}</b><small>{selectedPlan?.note}</small></span><strong>{selectedPlan?.price}</strong></div>
          <button className="lp-pay-button" onClick={continueCheckout}>Continue to secure payment <ArrowIcon /></button>
          {!checkoutUrls[checkoutPlan] && <small className="lp-preview-note">Payment preview mode · add the gateway URL to activate live checkout.</small>}
          <div className="lp-secure-line"><span>⌾ Secure gateway</span><span>No card data touches Bitling</span></div>
        </> : <div className="lp-success">
          <div className="lp-success-icon">✓</div><span>PAYMENT FLOW COMPLETE</span><h2 id="checkout-title">Your Bitling is ready.</h2><p>{email ? `We’ll send the receipt and license to ${email}.` : "Your receipt and license are on the way."}</p>
          <div className="lp-download-card"><img src="/brand/bitling-ai-app-icon.png" alt="Bitling AI app icon" /><span><b>Bitling AI for macOS</b><small>Apple silicon · Early access</small></span>{downloadUrl ? <a href={downloadUrl}>Download .dmg ↓</a> : <button onClick={() => setCheckoutError("Add VITE_MAC_DOWNLOAD_URL to deliver the signed app build.")}>Download .dmg ↓</button>}</div>
          {checkoutError && <div className="lp-checkout-error" role="status">{checkoutError}</div>}
          <ol><li><b>1</b> Open the downloaded DMG</li><li><b>2</b> Drag Bitling AI into Applications</li><li><b>3</b> Launch and choose your companion</li></ol>
          <button className="lp-done-button" onClick={() => { setCheckoutPlan(null); setPurchaseComplete(false); }}>Done</button>
        </div>}
      </section>
    </div>}
  </main>;
}
