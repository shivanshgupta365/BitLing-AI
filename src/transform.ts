import type { FacingDirection, PetForm, TransformSnapshot } from "./types";

export const TRANSFORM_FRAME_COUNT = 8;
export const TRANSFORM_FRAME_MS = 105;

export function beginTransform(
  from: PetForm,
  facing: FacingDirection,
  transitionId: string = crypto.randomUUID(),
): TransformSnapshot {
  const to: PetForm = from === "robot" ? "truck" : "robot";
  return {
    transitionId,
    phase: to === "truck" ? "to-truck" : "to-robot",
    from,
    to,
    facing,
    frame: to === "truck" ? 0 : TRANSFORM_FRAME_COUNT - 1,
    frameCount: TRANSFORM_FRAME_COUNT,
  };
}

export function transformFrameAt(snapshot: TransformSnapshot, step: number) {
  const bounded = Math.max(0, Math.min(snapshot.frameCount - 1, step));
  return snapshot.phase === "to-robot"
    ? snapshot.frameCount - 1 - bounded
    : bounded;
}

export function idleTransform(form: PetForm, facing: FacingDirection): TransformSnapshot {
  return {
    transitionId: "",
    phase: "idle",
    from: form,
    to: form,
    facing,
    frame: form === "truck" ? TRANSFORM_FRAME_COUNT - 1 : 0,
    frameCount: TRANSFORM_FRAME_COUNT,
  };
}
