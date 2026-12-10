import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { HudPanelName, HudPanelNode } from "./hudPanelLayout";
import type { ClientInstallation } from "./windows/settings/agents/clientModel";

export interface HudLayout {
  accent: string | null;
  surfaceOpacity: number | null;
  compact: boolean;
  tabOrder: string[];
  hiddenWidgets: string[];
  caption: string | null;
  panels?: Partial<Record<HudPanelName, HudPanelNode | null>>;
}

export interface HudDesign {
  enabled: boolean;
  revision: number;
  draft: boolean;
  layout: HudLayout;
}

export interface AgentToolStatus {
  enabled: boolean;
  running: boolean;
  command: string | null;
  args: string[];
  claudePluginDir: string;
  passLimit: number | null;
  preferences: MessagingPreferences;
}

export interface MessagingPreferences {
  startFolders: string[];
  kimiDesktopDelivery: boolean;
  antigravityDelivery: boolean;
  enabled: boolean;
  asUser: boolean;
  replies: "never" | "whenNeeded" | "always";
  steerOnOwn: boolean;
  limit: number | null;
  claudeMessages: boolean;
  deepseekMessages: boolean;
}

/** One capability Agent HUD put into a client, as the diagnostics backend
 * decides it: what it is, why, and the actions that repair it. */
export interface McpCapability {
  state: string;
  reason: string | null;
  actions: string[];
  evidence: {
    config?: string;
    entry?: unknown;
    command?: string | null;
    commandExists?: boolean;
    commandCurrent?: boolean;
    sessions?: string[];
    version?: string | null;
    shipped?: string;
    hook?: boolean;
    recorded?: boolean;
    process?: boolean;
  };
}

export interface McpClientRow {
  id: string;
  name: string;
  available: boolean;
  installed: boolean;
  /** The tools capability: not_installed, removed, turned_off, unreadable,
   * configured, connected, path_invalid, update_pending, cut. */
  state: string;
  reason: string | null;
  actions: string[];
  evidence: McpCapability["evidence"];
  tools: McpCapability;
  /** Two-way messaging, decided apart from the tools. */
  messages: McpCapability;
}

export interface AgentToolSession {
  id: string;
  client: string;
  title: string;
  projectName?: string | null;
  projectless?: boolean;
  reachable: boolean | null;
  reason: string | null;
  stop?: {turn: string};
}

export interface FlightEvent {
  lane: string;
  from: string;
  to: string;
  fromLeft: boolean;
  arrives: boolean;
  falls: boolean;
  fromSession: string;
  toSession: string;
}

export interface MessageReceipt {
  workspaceTask?: string;
  canWithdraw?: boolean;
  id: string;
  from: string | null;
  to: string | null;
  client: string;
  /** `launched` and `awaiting_trust` are what a Claude Code start answers
   * with before its first message is confirmed; `started` means confirmed. */
  state: "queued" | "launched" | "awaiting_trust" | "started" | "steered" | "interrupted" | "failed" | "uncertain" | "cancelled" | "awaiting_pickup" | "picked_up" | "expired";
  atMs: number;
  reason: string | null;
}

export interface CaptureDraft {
  id: string;
  text: string;
  image: string | null;
}

export const agentTools = {
  design: () => invoke<HudDesign>("get_hud_design"),
  enableDesign: (enabled: boolean) => invoke<HudDesign>("set_hud_design_enabled", {enabled}),
  resolveDesign: (revision: number, save: boolean) => invoke<HudDesign>("resolve_hud_design", {revision, save}),
  onDesign: (fn: () => void) => listen("hud://design", fn),
  captureReady: (key: string) => invoke<void>("hud_capture_ready", {key}),
  status: () => invoke<AgentToolStatus>("agent_tools_status"),
  enableMessaging: (enabled: boolean) => invoke<AgentToolStatus>("set_agent_messaging", {enabled}),
  prepareClaude: () => invoke<Record<string, unknown>>("prepare_claude_messaging"),
  prepareDeliveryAddon: (client: string) => invoke<Record<string, unknown>>("prepare_delivery_addon", {client}),
  installVscodeBridge: () => invoke<Record<string, unknown>>("install_vscode_bridge"),
  sessions: () => invoke<{sessions: AgentToolSession[]}>("agent_tool_sessions"),
  messages: () => invoke<MessageReceipt[]>("agent_tool_messages"),
  withdraw: (id: string) => invoke<MessageReceipt>("withdraw_agent_message", { id }),
  stopTurn: (session: string, turn: string, requestId: string) =>
    invoke<MessageReceipt>("stop_agent_turn", {session, turn, requestId}),
  onFlight: (fn: (event: FlightEvent) => void) => listen<FlightEvent>("hud://flight", ({payload}) => fn(payload)),
  inspectorInfo: () => invoke<{endpoint: string | null; token: string}>("inspector_info"),
  inspectorDraft: () => invoke<CaptureDraft | null>("inspector_draft"),
  discardInspector: (id: string) => invoke<void>("discard_inspector_draft", {id}),
  onInspector: (fn: () => void) => listen("hud://inspector", fn),
  clipboardOffer: () => invoke<boolean>("clipboard_offer"),
  onClipboardOffer: (fn: (available: boolean) => void) =>
    listen<boolean>("hud://clipboard-offer", ({payload}) => fn(payload)),
  captureClipboard: () => invoke<void>("capture_clipboard"),
  setClipboardWatch: (enabled: boolean) => invoke<void>("set_clipboard_watch", {enabled}),
  preferences: () => invoke<MessagingPreferences>("get_messaging_preferences"),
  updatePreferences: (preferences: MessagingPreferences) => invoke<MessagingPreferences>("update_messaging_preferences", {preferences}),
  mcpClients: (action: "status" | "install" | "remove" | "turn_on" | "update", client?: string) =>
    invoke<{clients: McpClientRow[]}>("mcp_client_setup", {action, client}),
  sendInspector: (to: string, text: string, image: string | null, draftId: string | null) => {
    return invoke<MessageReceipt>("send_inspector_message", {to, text, image, draftId});
  },
  clientInstallation: (id: string) => invoke<ClientInstallation>("client_installation", { id }),
  refreshClientInstallation: (id: string) => invoke<ClientInstallation>("refresh_client_installation", { id }),
  setClientProgramPath: (id: string, path: string | null) => invoke<ClientInstallation>("set_client_program_path", { id, path }),
};
