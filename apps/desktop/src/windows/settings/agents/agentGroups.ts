import { ALL_AGENTS, getAgentMeta, WEB_SIGN_IN_AGENTS } from "../../../components/AgentBadge";
import type { ResolvedLanguage } from "../../../i18n";
import type {
  AccountQuotaView,
  AgentKind,
  HookConfigStatus,
} from "../../../types";
import type { HudSnapshotEx } from "../../../screenTypes";
import { pickText, type LocalizedText } from "../settingsShared";

export interface VendorGroupDef {
  id: string;
  label: LocalizedText;
  members: readonly AgentKind[];
}

export const VENDOR_GROUPS: readonly VendorGroupDef[] = [
  {
    id: "xai",
    label: { zh: "xAI", en: "xAI", ja: "xAI" },
    members: ["cursor", "grok_cli", "grok_bot"],
  },
  {
    id: "zhipu",
    label: { zh: "智谱", en: "Zhipu", ja: "Zhipu" },
    members: ["zcode", "glm"],
  },
  {
    id: "tencent",
    label: { zh: "腾讯", en: "Tencent", ja: "Tencent" },
    members: ["codebuddy", "codebuddy_cn", "workbuddy"],
  },
  {
    id: "alibaba",
    label: { zh: "阿里", en: "Alibaba", ja: "Alibaba" },
    members: ["qwen", "qoder", "qoder_cn", "qoder_work"],
  },
  {
    id: "bytedance",
    label: { zh: "字节", en: "ByteDance", ja: "ByteDance" },
    members: ["trae", "trae_cn", "ark"],
  },
  {
    id: "minimax",
    label: { zh: "MiniMax", en: "MiniMax", ja: "MiniMax" },
    members: ["minimax", "minimax_code"],
  },
  {
    id: "cline",
    label: { zh: "Cline", en: "Cline", ja: "Cline" },
    members: ["cline", "roo_code"],
  },
];

/** Default display priority matching Screenshot 3's clean ordering. */
export const AGENT_DISPLAY_ORDER: readonly AgentKind[] = [
  "antigravity",
  "claude_code",
  "codex",
  "copilot",
  "cursor",
  "grok_cli",
  "grok_bot",
  "hermes",
  "opencode",
  "pi",
  "oh_my_pi",
  "deepseek",
  "zcode",
  "glm",
  "codebuddy",
  "codebuddy_cn",
  "workbuddy",
  "gemini_cli",
  "openclaw",
  "kimi",
  "qwen",
  "qoder",
  "qoder_cn",
  "qoder_work",
  "trae",
  "trae_cn",
  "ark",
  "minimax",
  "minimax_code",
  "devin",
  "kilo",
  "mimo_code",
  "teleagent",
  "droid",
  "cline",
  "roo_code",
  "goose",
];

export { WEB_SIGN_IN_AGENTS };

const ANSWER_CAPABLE_AGENTS: ReadonlySet<AgentKind> = new Set([
  "claude_code",
  "codex",
  "antigravity",
  "cursor",
  "gemini_cli",
  "opencode",
  "workbuddy",
  "codebuddy",
  "codebuddy_cn",
  "qoder",
  "qoder_cn",
  "trae",
  "trae_cn",
]);

export interface AgentRowModel {
  agent: AgentKind;
  label: string;
  detected: boolean;
  hasLiveStatus: boolean;
  hasAnswers: boolean;
  hook?: HookConfigStatus;
  accounts: AccountQuotaView[];
  activeSessions: number;
}

export interface AgentListSection {
  key: string;
  vendorName: string | null;
  sharedEmails: string[];
  rows: AgentRowModel[];
}

const VENDOR_BY_AGENT = new Map<AgentKind, VendorGroupDef>();
for (const group of VENDOR_GROUPS) {
  for (const member of group.members) {
    VENDOR_BY_AGENT.set(member, group);
  }
}

export function buildAgentModels(
  snapshot: HudSnapshotEx,
  hookConfigs: HookConfigStatus[],
): AgentRowModel[] {
  const hookMap = new Map<AgentKind, HookConfigStatus>();
  for (const cfg of hookConfigs) hookMap.set(cfg.agent, cfg);

  const ordered = [
    ...AGENT_DISPLAY_ORDER,
    ...ALL_AGENTS.filter((a) => !AGENT_DISPLAY_ORDER.includes(a)),
  ];

  return ordered.map((agent) => {
    const hook = hookMap.get(agent);
    const accounts = (snapshot.accounts ?? []).filter((a) => a.agent === agent);
    const activeSessions = (snapshot.sessions ?? []).filter(
      (s) => s.agent === agent,
    ).length;
    const hasAccount = accounts.some(
      (a) =>
        a.status === "ok" ||
        a.status === "rate_limited" ||
        a.windows.length > 0 ||
        a.balance != null ||
        Boolean(a.account_label),
    );
    const detected = Boolean(
      hook?.installed || hook?.file_exists || activeSessions > 0 || hasAccount,
    );
    const hasLiveStatus = Boolean(
      hook?.installed || activeSessions > 0 || hook?.file_exists,
    );
    const hasAnswers = Boolean(
      (hook?.installed || activeSessions > 0) && ANSWER_CAPABLE_AGENTS.has(agent),
    );

    return {
      agent,
      label: getAgentMeta(agent).label,
      detected,
      hasLiveStatus,
      hasAnswers,
      hook,
      accounts,
      activeSessions,
    };
  });
}

function detectSharedEmails(rows: AgentRowModel[]): string[] {
  if (rows.length < 2) return [];
  const emailClients = new Map<string, Set<AgentKind>>();
  for (const row of rows) {
    for (const acc of row.accounts) {
      const label = (acc.account_label ?? "").trim();
      if (!label) continue;
      const set = emailClients.get(label) ?? new Set<AgentKind>();
      set.add(row.agent);
      emailClients.set(label, set);
    }
  }
  const shared: string[] = [];
  for (const [email, clients] of emailClients.entries()) {
    if (clients.size >= 2) shared.push(email);
  }
  return shared;
}

export function groupAgentModels(
  rows: AgentRowModel[],
  lang: ResolvedLanguage,
): AgentListSection[] {
  const sections: AgentListSection[] = [];
  const vendorIndex = new Map<string, number>();

  for (const row of rows) {
    const vendor = VENDOR_BY_AGENT.get(row.agent);
    if (!vendor) {
      sections.push({
        key: row.agent,
        vendorName: null,
        sharedEmails: [],
        rows: [row],
      });
      continue;
    }

    const existingIdx = vendorIndex.get(vendor.id);
    if (existingIdx != null) {
      sections[existingIdx].rows.push(row);
    } else {
      vendorIndex.set(vendor.id, sections.length);
      sections.push({
        key: `vendor:${vendor.id}`,
        vendorName: pickText(lang, vendor.label),
        sharedEmails: [],
        rows: [row],
      });
    }
  }

  return sections.map((sec) => {
    if (sec.vendorName && sec.rows.length > 1) {
      return { ...sec, sharedEmails: detectSharedEmails(sec.rows) };
    }
    return { ...sec, vendorName: null, sharedEmails: [] };
  });
}
