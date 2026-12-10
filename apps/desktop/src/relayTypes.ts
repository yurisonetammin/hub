import type { AgentKind } from "./types";

export type RelayKind = "auto" | "open_router" | "new_api" | "sub2_api" | "custom";
export type AntigravityQuotaEngine = "status_line" | "language_server" | "cli_usage";

export interface RelaySettings {
  enabled: boolean;
  kind: RelayKind;
  display_name?: string | null;
  display_group?: string | null;
  linked_account_id?: string | null;
  display_order?: number | null;
  custom: {
    endpoint: string;
    balance_pointer: string;
    divisor: number;
    currency: "USD" | "CNY";
    key_header: string | null;
  } | null;
}

export interface RelayView {
  host: string;
  agents: AgentKind[];
  detected_kind: RelayKind | null;
  has_key: boolean;
  group_ratio: number | null;
  priced_models: number;
  manual?: boolean;
}
