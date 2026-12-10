/**
 * Structured tool input → the command the card should show.
 *
 * Approval requests carry the client's structured input in `raw_args`; the
 * summary is often a paraphrase ("Run a shell command"), so the command itself
 * has to be pulled out and shown on the card.
 */

/** Keys that hold a runnable command, in priority order. */
const COMMAND_KEYS = [
  "command",
  "cmd",
  "commandLine",
  "command_line",
  "commandText",
  "shell_command",
  "script",
] as const;

/** Keys that may nest the real input one level down. */
const NESTED_KEYS = [
  "input",
  "tool_input",
  "toolInput",
  "arguments",
  "args",
  "parameters",
  "params",
] as const;

const MAX_DEPTH = 2;

function asCommandText(value: unknown): string | null {
  if (typeof value === "string") {
    const trimmed = value.trim();
    return trimmed.length > 0 ? trimmed : null;
  }
  if (Array.isArray(value)) {
    // argv form: every element must be a string, otherwise it is not a command.
    if (!value.every((item): item is string => typeof item === "string")) return null;
    const joined = value.join(" ").trim();
    return joined.length > 0 ? joined : null;
  }
  return null;
}

function commandFromRecord(record: Record<string, unknown>, depth: number): string | null {
  for (const key of COMMAND_KEYS) {
    if (!(key in record)) continue;
    const text = asCommandText(record[key]);
    if (text) return text;
  }
  if (depth <= 0) return null;
  for (const key of NESTED_KEYS) {
    const nested = record[key];
    if (!nested || typeof nested !== "object" || Array.isArray(nested)) continue;
    const text = commandFromRecord(nested as Record<string, unknown>, depth - 1);
    if (text) return text;
  }
  return null;
}

/** The command inside a structured tool input, or `null` when there is none. */
export function extractCommand(rawArgs: unknown): string | null {
  if (typeof rawArgs === "string") {
    try {
      return extractCommand(JSON.parse(rawArgs));
    } catch {
      return null;
    }
  }
  if (!rawArgs || typeof rawArgs !== "object" || Array.isArray(rawArgs)) return null;
  return commandFromRecord(rawArgs as Record<string, unknown>, MAX_DEPTH);
}

export interface InputPart {
  kind: "text" | "image";
  text: string;
}

const IMAGE_TYPES = new Set(["image", "image_url", "input_image", "output_image"]);

function looksLikeImage(value: Record<string, unknown>): boolean {
  const type = value.type;
  if (typeof type === "string" && IMAGE_TYPES.has(type)) return true;
  if (typeof value.image_url === "string" || (value.image_url && typeof value.image_url === "object")) {
    return true;
  }
  const mime = value.mime_type ?? value.mimeType ?? value.media_type;
  return typeof mime === "string" && mime.startsWith("image/");
}

function imageLabel(value: Record<string, unknown>, fallback: string): string {
  for (const key of ["name", "file_name", "fileName", "path", "file_path", "id"]) {
    const candidate = value[key];
    if (typeof candidate === "string" && candidate.trim().length > 0) {
      return candidate.trim();
    }
  }
  return fallback;
}

function walk(value: unknown, imageLabelText: string, out: InputPart[], depth: number): void {
  if (depth > 4 || out.length >= 32) return;
  if (typeof value === "string") {
    const trimmed = value.trim();
    if (trimmed.length > 0) out.push({ kind: "text", text: trimmed });
    return;
  }
  if (Array.isArray(value)) {
    for (const item of value) walk(item, imageLabelText, out, depth + 1);
    return;
  }
  if (!value || typeof value !== "object") return;
  const record = value as Record<string, unknown>;
  if (looksLikeImage(record)) {
    out.push({ kind: "image", text: imageLabel(record, imageLabelText) });
    return;
  }
  if (typeof record.text === "string") {
    const trimmed = record.text.trim();
    if (trimmed.length > 0) out.push({ kind: "text", text: trimmed });
    return;
  }
  for (const key of ["content", "parts", "items", "message"]) {
    if (key in record) walk(record[key], imageLabelText, out, depth + 1);
  }
}

/**
 * Flattens a structured input into displayable parts. Image inputs become a
 * text line (the caller supplies the localized placeholder) instead of a broken
 * `<img>` — the HUD has no access to the client's image bytes.
 */
export function describeInputParts(value: unknown, imagePlaceholder: string): InputPart[] {
  const out: InputPart[] = [];
  walk(value, imagePlaceholder, out, 0);
  return out;
}

/** Keeps the first occurrence of each key, so a repeated event shows once. */
export function uniqueBy<T>(items: readonly T[], keyOf: (item: T) => string): T[] {
  const seen = new Set<string>();
  const out: T[] = [];
  for (const item of items) {
    const key = keyOf(item);
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(item);
  }
  return out;
}
