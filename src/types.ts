export type PetState =
  | "idle"
  | "running-right"
  | "running-left"
  | "waving"
  | "jumping"
  | "failed"
  | "waiting"
  | "running"
  | "review"
  | "transforming"
  | "driving-right"
  | "driving-left";

export type PetForm = "robot" | "truck";
export type FacingDirection = "left" | "right";
export type TransformPhase = "idle" | "to-truck" | "to-robot";

export type TransformSnapshot = {
  transitionId: string;
  phase: TransformPhase;
  from: PetForm;
  to: PetForm;
  facing: FacingDirection;
  frame: number;
  frameCount: number;
};

export type VisualBounds = {
  x: number;
  y: number;
  width: number;
  height: number;
};

export type Expression =
  | "neutral"
  | "curious"
  | "proud"
  | "happy"
  | "thinking"
  | "concerned"
  | "excited";

export type ProviderId =
  | "local-slm"
  | "openai-api"
  | "anthropic-api"
  | "gemini-api"
  | "codex-cli"
  | "claude-cli"
  | "openai-compatible";

export type ActivityProfile =
  | "playful-polite"
  | "highly-active"
  | "calm-productivity";

export type BitlingOrigin = "bundled" | "user";
export type BitlingRenderer = "sprite-v2" | "procedural-svg-v1" | "image-cutout-v1";
export type BitlingActionKind = "timer" | "status" | "prompt" | "launcher" | "animation" | "custom";
export type CreatorSourceMode = "prompt" | "pictures" | "prompt-pictures";
export type EyeAnchors = {
  left: { x: number; y: number };
  right: { x: number; y: number };
};

export type BitlingManifestV1 = {
  manifestVersion: 1;
  id: string;
  name: string;
  role: string;
  origin: BitlingOrigin;
  renderer: BitlingRenderer;
  assets: {
    spritesheet?: string;
    vehicleAtlas?: string;
    signatureAtlas?: string;
    portrait?: string;
    proceduralSvg?: string;
  };
  hitbox: { x: number; y: number; width: number; height: number };
  movement: { style: string; speed: number; scale: number };
  animations: Record<string, { row: number; frames: number; frameMs: number }>;
  personality: { traits: string[]; greeting: string; palette: string[] };
  signatureAction: { kind: BitlingActionKind; label: string; defaultMinutes?: number };
  accessibilityText: string;
  createdAt: string;
  updatedAt: string;
  sourceMode: CreatorSourceMode | "bundled";
  runtimeVersion: string;
  spriteVersionNumber?: 2;
  eyeAnchors?: EyeAnchors;
};

export type BitlingDefinition = {
  manifest: BitlingManifestV1;
  nickname: string;
  installed: boolean;
  valid: boolean;
  issue?: string;
};

export type RegistrySnapshot = {
  bundled: BitlingDefinition[];
  user: BitlingDefinition[];
  selectedId: string;
  activeId?: string;
};

export type TimerSnapshot = {
  id: string;
  bitlingId: string;
  label: string;
  durationSeconds: number;
  remainingSeconds: number;
  running: boolean;
  completed: boolean;
  startedAt?: string;
};

export type RuntimeSnapshot = {
  selectedId: string;
  activeId?: string;
  activityProfile: ActivityProfile;
  soundEnabled: boolean;
  quietMode: boolean;
  reducedMotion: boolean;
  movementPaused: boolean;
  followForegroundDisplay: boolean;
  currentDisplay: string;
  lastLocalStatus: string;
  timer?: TimerSnapshot;
  switchInProgress: boolean;
};

export type BitlingDraft = {
  name: string;
  nickname: string;
  role: string;
  personality: string[];
  palette: string[];
  size: number;
  movement: string;
  speed: number;
  greeting: string;
  sound: boolean;
  reducedMotionBehavior: string;
  activityProfile: ActivityProfile;
  signatureKind: BitlingActionKind;
  signatureLabel: string;
  sourceMode: CreatorSourceMode;
  prompt: string;
  sanitizedImage?: string;
  eyeAnchors?: EyeAnchors;
};

export type CreatorSession = {
  id: string;
  sourceMode: CreatorSourceMode;
  pictures: CreatorPicture[];
  consentedProvider?: ProviderId;
};

export type CreatorPicture = {
  id: string;
  name: string;
  mime: string;
  width: number;
  height: number;
  size: number;
  dataUrl: string;
  palette: string[];
};

export type CreatorPreview = {
  draft: BitlingDraft;
  warnings: string[];
  ready: boolean;
};

export type SwitchTicket = {
  id: string;
  fromId?: string;
  toId: string;
  status: "validated" | "preloaded" | "committed" | "rolled-back";
  createdAt: string;
};

export type PetCommand =
  | "toggle-active"
  | "toggle-controls"
  | "toggle-chat"
  | "transform"
  | "signature-action"
  | "toggle-movement-paused"
  | "show-settings"
  | "escape";

export type PetEvent = {
  source: "user" | "ai" | "random" | "integration";
  state: PetState;
  expression: Expression;
  form: PetForm;
  lookDirection?: number;
  speech?: string;
  durationMs?: number;
  priority?: number;
  interruptible?: boolean;
};

export type ProviderChunk = {
  requestId: string;
  provider: ProviderId;
  delta: string;
  done?: boolean;
  error?: string;
};

export type MotionSnapshot = {
  x: number;
  y: number;
  velocityX: number;
  velocityY: number;
  heading: number;
  unlocked: boolean;
  active: boolean;
  form: PetForm;
  monitor: string;
  phase: "idle" | "roaming" | "chasing" | "manual" | "display-hop";
  targetDisplay?: string;
  boundaryHitCount?: number;
  boundaryStalled?: boolean;
};

export type SignatureActionResult = {
  bitlingId: string;
  kind: BitlingActionKind;
  message: string;
  animationState: PetState | "spirit-summon" | "custom-special";
  durationMs: number;
  timer?: TimerSnapshot;
  launcher?: string;
  status?: string;
  prompt?: string;
  targetForm?: PetForm;
};

export type SignatureActionEvent = {
  phase: "started" | "completed" | "failed";
  bitlingId: string;
  message: string;
  result?: SignatureActionResult;
  error?: string;
};

export type ChatRequest = {
  requestId: string;
  provider: ProviderId;
  model: string;
  prompt: string;
  secretName?: string;
  baseUrl?: string;
  cliPath?: string;
};

export type ChatResponse = {
  requestId: string;
  provider: ProviderId;
  text: string;
};

export type ChatDockSnapshot = {
  side: "left" | "right";
  x: number;
  y: number;
  width: number;
  height: number;
  visible: boolean;
  form: PetForm;
  petBounds: VisualBounds;
};

export type LiveCuePhase = "start" | "stream" | "complete" | "error";

export type LivePetCue = {
  requestId: string;
  phase: LiveCuePhase;
  expression: Expression;
  state: PetState;
  lookDirection: number;
};

export type ProviderStatusState =
  | "unavailable"
  | "signedOut"
  | "connecting"
  | "ready"
  | "error";

export type ProviderStatus = {
  id: ProviderId;
  state: ProviderStatusState;
  available?: boolean;
  authenticated?: boolean;
  detail: string;
};

export type CliConnectionMode = "browser" | "device";

export type AppSettings = {
  provider: ProviderId;
  model: string;
  baseUrl: string;
  secretName: string;
  movementSpeed: number;
  randomFrequency: number;
  speechDuration: number;
  quietMode: boolean;
  reducedMotion: boolean;
  followForegroundDisplay: boolean;
  codexCliPath: string;
  claudeCliPath: string;
  activityProfile: ActivityProfile;
  soundEnabled: boolean;
  keepSourceImages: boolean;
  localBrainEnabled: boolean;
};

export const DEFAULT_SETTINGS: AppSettings = {
  provider: "local-slm",
  model: "qwen2.5-coder-1.5b-instruct-q4_k_m",
  baseUrl: "",
  secretName: "openai-api-key",
  movementSpeed: 360,
  randomFrequency: 0.34,
  speechDuration: 5600,
  quietMode: false,
  reducedMotion: false,
  followForegroundDisplay: true,
  codexCliPath: "",
  claudeCliPath: "",
  activityProfile: "highly-active",
  soundEnabled: true,
  keepSourceImages: false,
  localBrainEnabled: true,
};

export type ChatMessage = {
  id: string;
  role: "user" | "assistant" | "system";
  text: string;
};
