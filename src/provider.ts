import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  ChatRequest,
  ChatResponse,
  CliConnectionMode,
  LiveCuePhase,
  LivePetCue,
  ProviderChunk,
  ProviderId,
  ProviderStatus,
  ProviderStatusState,
} from "./types";

const LOCAL_MODEL = "qwen2.5-coder-1.5b-instruct-q4_k_m";

const COMPLETE_PET_TAG = /\s*\[\s*pet\s*:[^\]]*\]\s*/gi;
const PARTIAL_PET_TAG = /\s*\[\s*p(?:e(?:t(?:\s*:[^\]]*)?)?)?$/i;

export function sanitizePetText(text: string) {
  return text.replace(COMPLETE_PET_TAG, " ").replace(PARTIAL_PET_TAG, "").replace(/[ \t]+\n/g, "\n").trim();
}

export function deriveLiveCue(
  text: string,
  phase: LiveCuePhase,
  side: "left" | "right",
  requestId: string,
): LivePetCue {
  const normalized = text.toLowerCase();
  const lookDirection = side === "right" ? 90 : 270;
  if (phase === "error") {
    return { requestId, phase, expression: "concerned", state: "failed", lookDirection };
  }
  if (phase === "start") {
    return { requestId, phase, expression: "thinking", state: "running", lookDirection };
  }

  const concerned = /\b(error|failed|failure|unable|cannot|can't|problem|warning|risk|sorry)\b/.test(normalized);
  const curious = /\b(question|clarif|which|choose|consider|perhaps|depends|could you)\b|\?/.test(normalized);
  const excited = /\b(done|complete|completed|success|fixed|ready|excellent|great|built|shipped)\b|!/.test(normalized);
  const proud = /\b(recommend|best|result|final|solution|implemented)\b/.test(normalized);

  if (phase === "complete") {
    return {
      requestId,
      phase,
      expression: concerned ? "concerned" : excited || proud ? "proud" : curious ? "curious" : "happy",
      state: concerned ? "failed" : curious ? "waiting" : "review",
      lookDirection,
    };
  }
  if (concerned) return { requestId, phase, expression: "concerned", state: "running", lookDirection };
  if (excited) return { requestId, phase, expression: "excited", state: "running", lookDirection };
  if (curious) return { requestId, phase, expression: "curious", state: "running", lookDirection };
  return { requestId, phase, expression: "thinking", state: "running", lookDirection };
}

export async function startProvider(request: ChatRequest): Promise<ChatResponse> {
  return invoke<ChatResponse>("chat_request", { request });
}

export async function cancelProvider(requestId: string) {
  await invoke("cancel_request", { requestId });
}

export async function getProviderStatuses(cliOverrides?: Partial<Record<"codex-cli" | "claude-cli", string>>) {
  try {
    const statuses = await invoke<Array<Omit<ProviderStatus, "state"> & { state?: ProviderStatusState }>>("provider_statuses", { cliOverrides });
    return statuses.map((status): ProviderStatus => ({
      ...status,
      state: status.state ?? (!status.available ? "unavailable" : status.authenticated ? "ready" : "signedOut"),
    }));
  } catch { return []; }
}

export function useReadyProviderOrLocal(settings: AppSettings, statuses: ProviderStatus[]): AppSettings {
  if (settings.provider === "local-slm") return settings;
  const selected = statuses.find((status) => status.id === settings.provider);
  if (selected?.state === "ready") return settings;
  const local = statuses.find((status) => status.id === "local-slm");
  if (local?.state !== "ready") return settings;
  return {
    ...settings,
    provider: "local-slm",
    model: LOCAL_MODEL,
    baseUrl: "",
    localBrainEnabled: true,
  };
}

export async function saveSecret(secretName: string, value: string) {
  if (value.trim()) await invoke("save_secret", { secretName, value });
}

export async function connectProvider(provider: "codex-cli" | "claude-cli", mode: CliConnectionMode, cliPath?: string) {
  await invoke("connect_cli", { provider, mode, cliPath: cliPath || undefined });
}

export async function waitForProviderReady(
  provider: ProviderId,
  onRefresh: (statuses: ProviderStatus[]) => void,
  cliOverrides?: Partial<Record<"codex-cli" | "claude-cli", string>>,
  signal?: AbortSignal,
) {
  const deadline = Date.now() + 5 * 60_000;
  while (!signal?.aborted && Date.now() < deadline) {
    const statuses = await getProviderStatuses(cliOverrides);
    if (signal?.aborted) break;
    onRefresh(statuses);
    const status = statuses.find((candidate) => candidate.id === provider);
    if (status?.state === "ready") return status;
    if (status?.state === "unavailable" || status?.state === "error") throw new Error(status.detail);
    await new Promise<void>((resolve) => window.setTimeout(resolve, 1000));
  }
  if (signal?.aborted) throw new DOMException("Connection cancelled", "AbortError");
  throw new Error(`Timed out waiting for ${provider} to connect.`);
}

export type { ProviderChunk };
