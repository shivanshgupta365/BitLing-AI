export type Vector = { x: number; y: number };

export function clamp(value: number, min: number, max: number) {
  return Math.max(min, Math.min(max, value));
}

export function moveFrame(
  position: Vector,
  velocity: Vector,
  axis: Vector,
  dt: number,
  speed: number,
  bounds: { width: number; height: number },
): { position: Vector; velocity: Vector; heading: number } {
  const seconds = Math.min(dt / 1000, 0.05);
  const length = Math.hypot(axis.x, axis.y) || 1;
  const normalized = axis.x || axis.y ? { x: axis.x / length, y: axis.y / length } : { x: 0, y: 0 };
  const curve = Math.sin(performance.now() / 380 + position.x / 90) * 0.22;
  const target = {
    x: (normalized.x - normalized.y * curve) * speed,
    y: (normalized.y + normalized.x * curve) * speed,
  };
  const response = normalized.x || normalized.y ? 9 : 6;
  const nextVelocity = {
    x: velocity.x + (target.x - velocity.x) * Math.min(1, response * seconds),
    y: velocity.y + (target.y - velocity.y) * Math.min(1, response * seconds),
  };
  const nextPosition = {
    x: clamp(position.x + nextVelocity.x * seconds, 8, Math.max(8, bounds.width - 244)),
    y: clamp(position.y + nextVelocity.y * seconds, 8, Math.max(8, bounds.height - 252)),
  };
  return {
    position: nextPosition,
    velocity: nextVelocity,
    heading: Math.atan2(nextVelocity.y, nextVelocity.x),
  };
}

export function directionFromVelocity(velocity: Vector) {
  if (Math.hypot(velocity.x, velocity.y) < 22) return undefined;
  return ((Math.atan2(velocity.y, velocity.x) * 180) / Math.PI + 360) % 360;
}
