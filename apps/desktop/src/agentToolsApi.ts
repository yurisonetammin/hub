import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { HudPanelName, HudPanelNode } from "./hudPanelLayout";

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
  enabled: boolean;
  asUser: boolean;
  replies: "never" | "whenNeeded" | "always";
  steerOnOwn: boolean;
  limit: number | null;
  claudeMessages: boolean;
  deepseekMessages: boolean;
}

export interface McpClientRow {
  id: string;
  name: string;
  available: boolean;
  installed: boolean;
}

export interface AgentToolSession {
  id: string;
  client: string;
  title: string;
  reachable: boolean | null;
  reason: string | null;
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
  id: string;
  from: string | null;
  to: string | null;
  client: string;
  state: "queued" | "started" | "steered" | "failed" | "uncertain";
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
  sessions: () => invoke<{sessions: AgentToolSession[]}>("agent_tool_sessions"),
  messages: () => invoke<MessageReceipt[]>("agent_tool_messages"),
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
  mcpClients: (action: "status" | "install" | "remove", client?: string) =>
    invoke<{clients: McpClientRow[]}>("mcp_client_setup", {action, client}),
  sendInspector: (to: string, text: string, image: string | null, draftId: string | null) => {
    return invoke<MessageReceipt>("send_inspector_message", {to, text, image, draftId});
  },
};
