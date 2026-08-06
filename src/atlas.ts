import type { PetEvent, PetForm, PetState, TransformSnapshot } from "./types";

const robotFrameCounts: Record<Exclude<PetState, "transforming" | "driving-right" | "driving-left">, number> = {
  idle: 6,
  "running-right": 8,
  "running-left": 8,
  waving: 4,
  jumping: 5,
  failed: 8,
  waiting: 6,
  running: 6,
  review: 6,
};

const robotRowByState: Record<keyof typeof robotFrameCounts, number> = {
  idle: 0,
  "running-right": 1,
  "running-left": 2,
  waving: 3,
  jumping: 4,
  failed: 5,
  waiting: 6,
  running: 7,
  review: 8,
};

export const ATLAS_URL = "/pets/atlas/spritesheet.webp";
export const VEHICLE_ATLAS_URL = "/pets/atlas/vehicle-atlas.webp";
export const CELL_WIDTH = 192;
export const CELL_HEIGHT = 208;

export type SpriteFrame = { atlas: string; column: number; row: number; scale?: number; flipX?: boolean };

function robotFrame(event: PetEvent, tick: number): SpriteFrame {
  if (event.lookDirection !== undefined && (event.state === "idle" || (event.source === "ai" && tick % 3 === 0))) {
    const normalized = ((event.lookDirection % 360) + 360) % 360;
    const frame = Math.round(normalized / 22.5) % 16;
    return { atlas: ATLAS_URL, column: frame % 8, row: frame < 8 ? 9 : 10 };
  }
  let state = event.state in robotRowByState ? event.state as keyof typeof robotRowByState : "idle";
  if (event.source === "ai" && event.state === "running") {
    if (event.expression === "concerned") state = "failed";
    else if (event.expression === "curious") state = "waiting";
    else if (event.expression === "excited") state = "jumping";
    else if (event.expression === "happy") state = "waving";
  }
  return { atlas: ATLAS_URL, column: tick % robotFrameCounts[state], row: robotRowByState[state] };
}

export function frameFor(event: PetEvent, tick: number, transform?: TransformSnapshot): SpriteFrame {
  if (transform && transform.phase !== "idle") {
    return {
      atlas: VEHICLE_ATLAS_URL,
      column: transform.frame,
      row: 0,
      scale: 1.02,
      flipX: transform.facing === "left",
    };
  }
  if (event.form === "robot" && event.state !== "transforming") return robotFrame(event, tick);
  return { atlas: VEHICLE_ATLAS_URL, column: tick % 8, row: event.state === "driving-left" ? 2 : 1, scale: 1.07 };
}

export function formMotionState(form: PetForm, movingRight: boolean) {
  if (form === "truck") return movingRight ? "driving-right" : "driving-left";
  return movingRight ? "running-right" : "running-left";
}
