# Bitling AI — native macOS creator platform

Bitling AI is a proper macOS application built with Tauri 2, React/TypeScript, and Rust. The React bundle is embedded inside the bundled app as its native webview interface; it is not a hosted product webapp. A future public website is landing-page-only and is intentionally outside this runtime.

The macOS process owns exactly one transparent desktop companion window, one transient chat/control window, and one normal decorated 980×700 platform window. Closing the platform hides it while the menu-bar process, active companion, timers, shortcuts, provider streams, and persisted state continue running.

The Starter Six are Atlas, Miso, Byte, Orbit, Ember, and El Drago. Each uses a full v2 `1536×2288` sprite atlas with nine behavior rows and sixteen pointer-gaze directions. Atlas retains its robot/truck transform; El Drago summons the Dragon Emperor; the others add focus, launcher, runtime-status, and creative-break signatures.

## Controls

| Control | What it does |
| --- | --- |
| `Command + Shift + Space` | Hide or restore the active Bitling while keeping the menu-bar service available. |
| `Command + Shift + Z` or triple-click | Reveal exactly three controls: Chat, Move, and Bitling AI. |
| `Command + Shift + X` | Open or close the transient chat/control dock. |
| `Command + Shift + T` | Trigger the active Bitling’s signature: Atlas transforms robot ↔ truck; El Drago summons the Dragon Emperor; a created Bitling runs its named custom special. |
| Double-click | Lock or unlock manual movement. |
| Drag | Reposition the active Bitling anywhere on its current display. |
| `Esc` | Stop manual movement and close transient UI. |

Single-click pats, hover curiosity, drag/landing reactions, pointer-driven gaze, timers, and signature actions make each companion feel alive without stealing focus or blocking clicks. El Drago continuously left-spins its outer ring while the recessed Dragon face-bolt stays fixed; after five display-edge impacts it waits at the boundary until you drag it clear, use the movement pad, or unlock W/A/S/D. The scheduler exposes all three persisted activity profiles—Playful but polite, Highly active, and Calm productivity—with Highly active as the initial default. Reduced Motion overrides autonomous travel, chasing, springs, and large transforms.

The chat/control dock is a compact native companion window, not a browser page. It docks beside the pet, follows movement, parses local slash commands before provider dispatch, and exposes movement, timer/signature, nickname, sound, Reduced Motion, activity profile, switching, platform opening, and deactivation controls.

The transparent companion and chat windows use macOS status-window level and fullscreen-auxiliary Space behavior without native shadows. Standard fullscreen applications remain usable without focus stealing.

On macOS, use **Enable global gestures** in the Control Dock once, then enable Bitling AI in Input Monitoring if macOS asks.

## AI connections

New installations default to the bundled On-device Brain: Qwen2.5-Coder 1.5B Instruct Q4_K_M running through pinned llama.cpp Metal. It needs roughly 1.2 GB of disk space and several GB of working memory, stays text-only, and receives no shell, filesystem, network, or tool access. Existing installations preserve their selected provider. Intelligence settings also support OpenAI, Anthropic, Gemini, OpenAI-compatible APIs, and officially authenticated Codex and Claude CLIs.

- API credentials are stored only in macOS Keychain or Windows Credential Manager.
- Existing credentials under the legacy Atlas/Optimus service names are migrated on first use.
- Settings export never contains credential values.
- Codex and Claude authentication remains inside their official CLI flows.
- Provider responses stream into the chat dock and drive companion reactions.

## Creator and local storage

The native Create surface supports prompt, 1–4 pictures, and prompt-plus-pictures. Local prompt creation maps text into validated attributes and safe predefined SVG components. Picture ingestion accepts PNG, JPEG, WebP, and macOS-native HEIC/HEIF conversion, then decodes, resizes to a 2048 px long edge, re-encodes, strips metadata, and validates the 20 MB / 40 megapixel limits. Optional normalized eye anchors add procedural blinking without face recognition.

Cloud picture processing is opt-in behind provider-specific consent; CLI and offline creation remain prompt/local-only. User packs are staged, validated, and atomically installed under `~/Library/Application Support/Bitling AI/bitlings/`. Provider credentials remain in Keychain.

## Development

```bash
pnpm install
pnpm tauri:dev
```

Checks:

```bash
pnpm test
pnpm build
(cd src-tauri && cargo test)
(cd src-tauri && cargo clippy --all-targets --all-features -- -D warnings)
```

## Packaging

```bash
pnpm exec tauri build --bundles app,dmg
```

The `.app` and `.dmg` are written below `src-tauri/target/release/bundle/`. Signing and notarization are intentionally excluded from this build phase.

## Artwork

Atlas's approved v2 robot and vehicle atlases remain intact. Miso, Byte, Orbit, and Ember have complete release runs under `runs/`, including contact sheets, GIF previews, labeled direction sheets, blind direction QA, continuity reports, deterministic atlas validation, and chroma-despill validation.

Bitling AI also ships its own original teal, coral, cream, and gold companion-spark identity. The generated master, app icon, favicon sizes, Apple touch icon, social/landing card, macOS `.icns`, Windows `.ico`, and platform-specific icon sets live under `public/brand/`, `public/`, and `src-tauri/icons/`. The same mark appears in the native platform sidebar, loading state, Dock/app bundle, and menu-bar item.
