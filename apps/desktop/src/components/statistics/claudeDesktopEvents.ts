/**
 * Claude Desktop event shapes — **not wired in yet**.
 *
 * The task book asks for a desensitized sample to confirm the event format
 * before integrating. No Claude Desktop sample was available in this round, and
 * the Claude client code (`mcp/clients/claude.rs`, `mcp/follow_up.rs`) is owned
 * by another work package, so nothing here is connected to a live source.
 *
 * Once samples exist, `normalizeClaudeDesktopEvent` is the single place to
 * confirm the field names, and `followUpOptions` covers the "no `wrap_up`"
 * case: the follow-up tab is derived from whatever options the event carries.
 */

export interface ClaudeDesktopEvent {
  /** Stable key used to collapse a repeated event to one card. */
  key: string;
  kind: "message" | "follow_up" | "unknown";
  text: string;
  /** True when the event has no `wrap_up` and a follow-up tab is offered. */
  needsFollowUp: boolean;
  options: string[];
}

function firstString(record: Record<string, unknown>, keys: readonly string[]): string | null {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "string" && value.trim().length > 0) return value.trim();
  }
  return null;
}

function optionLabels(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const out: string[] = [];
  for (const item of value) {
    if (typeof item === "string" && item.trim().length > 0) {
      out.push(item.trim());
    } else if (item && typeof item === "object") {
      const label = firstString(item as Record<string, unknown>, ["label", "title", "text", "name"]);
      if (label) out.push(label);
    }
  }
  return out;
}

/** Best-effort normalization; returns `null` for anything unrecognizable. */
export function normalizeClaudeDesktopEvent(raw: unknown): ClaudeDesktopEvent | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const record = raw as Record<string, unknown>;
  const id = firstString(record, ["id", "event_id", "eventId", "uuid", "message_id", "messageId"]);
  const text = firstString(record, ["text", "message", "content", "body", "prompt"]);
  if (!id && !text) return null;

  const options = optionLabels(
    record.options ?? record.follow_up_options ?? record.followUpOptions ?? record.choices,
  );
  const hasWrapUp = "wrap_up" in record || "wrapUp" in record;
  const kind = options.length > 0 ? "follow_up" : text ? "message" : "unknown";

  return {
    key: id ?? text ?? "unknown",
    kind,
    text: text ?? "",
    needsFollowUp: !hasWrapUp && options.length > 0,
    options,
  };
}

/** The follow-up tab's options for an event that carries no `wrap_up`. */
export function followUpOptions(event: ClaudeDesktopEvent): string[] {
  return event.needsFollowUp ? event.options : [];
}
