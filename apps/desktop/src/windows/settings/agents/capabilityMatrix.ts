/** The capability matrix of one client: every item the message page shows,
 * sorted into what works now, what works once something is configured, what
 * something else does and what nothing does.
 *
 * Nothing here decides anything. Each row is read from a field the backend
 * answered — A's `features`, `capabilities` and `findings`, B's diagnosed
 * `state` / `reason` / `actions`, `client_services`, and the route options
 * the preferences carry — so the interface, the MCP tools and a direct
 * Tauri call all read the same conclusion. */
import type {
  CapabilityKind,
  CapabilityRow,
  ClientCard,
  ClientFinding,
  ClientServiceState,
  DeliveryRouteOption,
  DiagCapability,
} from "./clientModel";

/** Everything the matrix reads beside the card itself. */
export interface CapabilityInput {
  service: ClientServiceState | null;
  mcpId: string | null;
  tools: DiagCapability | null;
  channel: DiagCapability | null;
  readFailed: boolean;
  routes: DeliveryRouteOption[];
}

/** A feature row's own state, as the client catalog answers it. */
const FEATURE_KIND: Record<string, CapabilityKind> = {
  ready: "supported",
  off: "supported",
  depends: "elsewhere",
  needs_config: "needs_config",
  read_failed: "needs_config",
  unverified: "unsupported",
  unsupported: "unsupported",
};

/** A diagnosed component's state, as the diagnostics backend answers it. */
const DIAG_KIND: Record<string, CapabilityKind> = {
  connected: "supported",
  configured: "supported",
  not_installed: "needs_config",
  removed: "needs_config",
  turned_off: "needs_config",
  path_invalid: "needs_config",
  update_pending: "needs_config",
  unreadable: "needs_config",
  cut: "needs_config",
  unknown: "unsupported",
};

/** What `client_services` answers with for messages. */
const SERVICE_KIND: Record<string, CapabilityKind> = {
  ready: "supported",
  off: "supported",
  needs_config: "needs_config",
  read_failed: "needs_config",
  unsupported: "unsupported",
};

/** The states whose reason the backend does not stand behind, so the
 * interface shows its own wording instead. */
const WITHHELD = new Set(["cut", "unknown"]);

function row(id: string, kind: CapabilityKind, reason: string | null, extra: Partial<CapabilityRow> = {}): CapabilityRow {
  return { id, kind, reason, withheld: false, evidence: [], actions: [], ...extra };
}

function findingOf(card: ClientCard, item: string): ClientFinding | undefined {
  return card.findings.find((have) => have.item === item);
}

/** One of the person's switches: the capability answer decides the kind, the
 * feature row's own reason is the one worth showing. */
function featureRow(card: ClientCard, id: string): CapabilityRow {
  const feature = card.features.find((have) => have.id === id);
  const capability = card.capabilities.find((have) => have.op === id);
  const state = feature?.state ?? "unknown";
  const reason = feature?.reason ?? capability?.reason ?? null;
  if (state === "depends") return row(id, "elsewhere", reason);
  if (capability) {
    if (capability.supported) {
      return row(id, capability.reason === "unverified" ? "unsupported" : "supported", reason);
    }
    const needs = capability.reason === "not_installed" || capability.reason === "unknown";
    return row(id, needs ? "needs_config" : "unsupported", reason);
  }
  return row(id, FEATURE_KIND[state] ?? "unsupported", reason);
}

/** A diagnosed component, with the repairs the backend names for it. */
function diagRow(id: string, capability: DiagCapability | null, fallback: CapabilityRow): CapabilityRow {
  if (!capability) return fallback;
  const state = capability.state;
  return row(id, DIAG_KIND[state] ?? "unsupported", capability.reason, {
    withheld: WITHHELD.has(state),
    actions: capability.actions,
  });
}

/** One of the session-side answers A's findings carry. */
function findingRow(card: ClientCard, id: string, item: string): CapabilityRow {
  const found = findingOf(card, item);
  if (!found) return row(id, "unsupported", null, { withheld: true });
  const evidence = found.evidence;
  if (found.state === "yes") return row(id, "supported", null, { evidence });
  if (found.state === "unknown") return row(id, "needs_config", found.reason, { evidence });
  const reason = found.reason;
  // A desktop application can be opened but no session can be started in it:
  // the session is made another way, in the client itself.
  const kind: CapabilityKind = reason === "desktop_app"
    ? "elsewhere"
    : reason === "not_installed" || reason === "unknown" || reason === "no_program_path"
      ? "needs_config"
      : "unsupported";
  return row(id, kind, reason, { evidence });
}

function messagesRow(input: CapabilityInput): CapabilityRow {
  const state = input.service?.messages;
  const fallback = row("messages", SERVICE_KIND[state ?? ""] ?? "unsupported", null, { withheld: !input.service });
  return diagRow("messages", input.channel, fallback);
}

function toolsRow(input: CapabilityInput): CapabilityRow {
  if (!input.mcpId) return row("tools", "unsupported", "mcp_no_setup");
  if (input.readFailed) return row("tools", "needs_config", "read_failed");
  return diagRow("tools", input.tools, row("tools", "needs_config", null, { withheld: true }));
}

/** Receiving: the host's own answer for this client, with the completion
 * hook's way of doing it kept apart from the ordinary one. */
function receiveRow(card: ClientCard, input: CapabilityInput): CapabilityRow {
  const reach = findingOf(card, "reachable");
  const evidence = reach?.evidence ?? [];
  const state = input.service?.messages;
  if (state === undefined) return row("receive", "unsupported", null, { withheld: true, evidence });
  if (state === "unsupported") return row("receive", "unsupported", findingOf(card, "send")?.reason ?? null, { evidence });
  if (input.service?.atStop) return row("receive", "elsewhere", "at_stop", { evidence });
  return row("receive", SERVICE_KIND[state] ?? "needs_config", reach?.reason ?? null, { evidence });
}

/** Inserting into a running turn: only a route the backend says steers and
 * says reaches this client does it. */
function steerRow(input: CapabilityInput): CapabilityRow {
  const routes = input.routes;
  if (routes.length === 0) return row("steer", "unsupported", "no_steer_route");
  const able = routes.filter((option) => option.steers && option.reaches);
  if (able.length > 0) return row("steer", "supported", null, { evidence: able.map((option) => `route: ${option.route}`) });
  const blocked = routes.find((option) => option.steers && !option.reaches);
  return row("steer", "unsupported", blocked?.reason ?? "no_steer_route");
}

/** Every item of the matrix, in the order the page shows them: the person's
 * switches, the two components Agent HUD puts into a client, then the
 * operations. */
export function capabilityRows(card: ClientCard, input: CapabilityInput): CapabilityRow[] {
  return [
    featureRow(card, "enabled"),
    featureRow(card, "live"),
    featureRow(card, "notify"),
    featureRow(card, "answer"),
    featureRow(card, "auto_approve"),
    messagesRow(input),
    toolsRow(input),
    findingRow(card, "send", "send"),
    receiveRow(card, input),
    findingRow(card, "start", "start"),
    findingRow(card, "stop", "stop"),
    steerRow(input),
  ];
}
