import type { AgentKind } from "../../../types";

export interface ClientFeature {
  id: string;
  state: string;
  operable: boolean;
  value: boolean | null;
  reason: string | null;
}

export interface ClientCard {
  id: string;
  agent: AgentKind;
  label: string;
  vendor: string;
  legacy: boolean;
  rank: number;
  presence: string;
  evidence: string[];
  enabled: boolean;
  features: ClientFeature[];
  account_ids: string[];
  merged: boolean;
  merge_peers: string[];
  quota_role: string;
  refresh: string;
  launch_path: string | null;
  unverified: string[];
}

export interface ClientPrefPatch {
  enabled?: boolean;
  live?: boolean;
  notify_done?: boolean;
  answer?: boolean;
  auto_approve?: boolean;
}

const VENDOR_LABEL: Record<string, { zh: string; en: string; ja: string }> = {
  openai: { zh: "OpenAI", en: "OpenAI", ja: "OpenAI" },
  anthropic: { zh: "Anthropic", en: "Anthropic", ja: "Anthropic" },
  google: { zh: "Google", en: "Google", ja: "Google" },
  moonshot: { zh: "月之暗面", en: "Moonshot", ja: "Moonshot" },
  alibaba: { zh: "阿里", en: "Alibaba", ja: "Alibaba" },
  zhipu: { zh: "智谱", en: "Zhipu", ja: "Zhipu" },
  bytedance: { zh: "字节", en: "ByteDance", ja: "ByteDance" },
  minimax: { zh: "MiniMax", en: "MiniMax", ja: "MiniMax" },
};

export function vendorLabel(vendor: string, lang: string): string {
  const row = VENDOR_LABEL[vendor];
  if (!row) return vendor;
  if (lang === "zh-CN") return row.zh;
  if (lang === "ja") return row.ja;
  return row.en;
}
