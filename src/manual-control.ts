export type ManualControlKey = "w" | "a" | "s" | "d";

export function manualControlKey(input: {
  key: string;
  repeat?: boolean;
  metaKey?: boolean;
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
  editable?: boolean;
}): ManualControlKey | undefined {
  const key = input.key.toLowerCase();
  if (input.repeat || input.metaKey || input.ctrlKey || input.altKey || input.shiftKey || input.editable) return undefined;
  return (["w", "a", "s", "d"] as const).find((candidate) => candidate === key);
}
