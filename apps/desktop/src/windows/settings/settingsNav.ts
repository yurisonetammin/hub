import {
  Coins,
  CreditCard,
  Download,
  FlaskConical,
  Monitor,
  Network,
  Puzzle,
  Server,
  Settings2,
  Waypoints,
} from "lucide-react";
import type { LocalizedText } from "./settingsShared";

export type SettingsSectionId =
  | "general"
  | "display"
  | "agents"
  | "relays"
  | "prices"
  | "remote"
  | "lan"
  | "subscriptions"
  | "experimental"
  | "updates";

export type SidebarGroupId = "hud" | "agents" | "network" | "about";

export interface SettingsNavItem {
  id: SettingsSectionId;
  group: SidebarGroupId;
  labelKey: string;
  desc: LocalizedText;
  color: string;
  Icon: typeof Settings2;
}

export const SIDEBAR_GROUPS: ReadonlyArray<{ id: SidebarGroupId; labelKey: string }> = [
  { id: "hud", labelKey: "settings.group_hud" },
  { id: "agents", labelKey: "settings.group_agents" },
  { id: "network", labelKey: "settings.group_network" },
  { id: "about", labelKey: "settings.group_about" },
];

export const SETTINGS_NAV_ITEMS: readonly SettingsNavItem[] = [
  {
    id: "general",
    group: "hud",
    labelKey: "settings.sidebar_general",
    desc: {
      zh: "外观主题、界面语言、额度显示、提醒与快捷键。",
      en: "Appearance, language, quota display, alerts and shortcuts.",
      ja: "外観、言語、クォータ表示、通知とショートカット。",
    },
    color: "#8e8e93",
    Icon: Settings2,
  },
  {
    id: "display",
    group: "hud",
    labelKey: "settings.sidebar_display",
    desc: {
      zh: "每块屏幕上的 HUD 和它的面板。",
      en: "The HUD and its panel on each screen.",
      ja: "各画面の HUD とホバーパネルの設定。",
    },
    color: "#7c65e8",
    Icon: Monitor,
  },
  {
    id: "agents",
    group: "agents",
    labelKey: "settings.sidebar_agents",
    desc: {
      zh: "Agent HUD 关注哪些智能体，以及它们的账户。",
      en: "Which agents Agent HUD follows, and their accounts.",
      ja: "監視するエージェントとアカウントの管理。",
    },
    color: "#30b0c7",
    Icon: Puzzle,
  },
  {
    id: "relays",
    group: "agents",
    labelKey: "settings.sidebar_relays",
    desc: {
      zh: "智能体连接的 API 中转站与余额读取模板。",
      en: "The API relays your agents go through and balance readers.",
      ja: "エージェントが利用する API リレーと残高取得。",
    },
    color: "#ff9500",
    Icon: Waypoints,
  },
  {
    id: "prices",
    group: "agents",
    labelKey: "settings.sidebar_pricing",
    desc: {
      zh: "每个模型的计价标准、汇率、自定义单价与每日预算。",
      en: "Model pricing catalog, exchange rate, overrides and daily budget.",
      ja: "モデル単価、為替レート、カスタム価格と日次予算。",
    },
    color: "#34c759",
    Icon: Coins,
  },
  {
    id: "remote",
    group: "network",
    labelKey: "settings.sidebar_remote",
    desc: {
      zh: "WSL2 发行版日志扫描与远程会话桥接。",
      en: "WSL2 distro log scanning and remote session bridge.",
      ja: "WSL2 ディストリビューション監視とリモートブリッジ。",
    },
    color: "#5856d6",
    Icon: Server,
  },
  {
    id: "lan",
    group: "network",
    labelKey: "settings.sidebar_lan",
    desc: {
      zh: "本地 HTTP 桥接、浏览器扩展与局域网设备互联。",
      en: "Local HTTP bridge, browser inspector and LAN companion status.",
      ja: "ローカル HTTP ブリッジと LAN 連携ステータス。",
    },
    color: "#af52de",
    Icon: Network,
  },
  {
    id: "subscriptions",
    group: "network",
    labelKey: "settings.sidebar_subscription",
    desc: {
      zh: "官方账户套餐额度、预付余额与 ROI 价值概览。",
      en: "Official account quotas, prepaid balances and plan value.",
      ja: "公式アカウントのクォータ、残高、プラン価値。",
    },
    color: "#30d158",
    Icon: CreditCard,
  },
  {
    id: "experimental",
    group: "about",
    labelKey: "settings.sidebar_experimental",
    desc: {
      zh: "边缘流光工作室、活体机器人与仍在试验中的视觉特性。",
      en: "Edge glow studio, living bots and experimental visual features.",
      ja: "エッジグロウ、リビングボット、実験的な機能。",
    },
    color: "#ff2d55",
    Icon: FlaskConical,
  },
  {
    id: "updates",
    group: "about",
    labelKey: "settings.sidebar_updates",
    desc: {
      zh: "应用版本、运行防护与通道健康诊断。",
      en: "App version, runtime hardening and channel diagnostics.",
      ja: "アプリバージョン、保護状態とヘルス診断。",
    },
    color: "#ff6482",
    Icon: Download,
  },
];

export const VALID_SECTIONS: SettingsSectionId[] = SETTINGS_NAV_ITEMS.map((item) => item.id);

const LEGACY_SECTION_MAP: Record<string, SettingsSectionId> = {
  appearance: "display",
  glow: "display",
  displays: "display",
  system: "general",
  pricing: "prices",
  subscription: "subscriptions",
  "local-network": "lan",
  "agent-plugins": "agents",
};

export function normalizeSettingsSection(raw?: string | null): SettingsSectionId {
  if (!raw) return "display";
  const key = raw.split("/")[0]?.trim().toLowerCase() ?? "";
  if (key in LEGACY_SECTION_MAP) return LEGACY_SECTION_MAP[key];
  if (VALID_SECTIONS.includes(key as SettingsSectionId)) {
    return key as SettingsSectionId;
  }
  return "display";
}
