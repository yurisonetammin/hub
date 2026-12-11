import type { AgentKind } from "../../../types";

export const FILTER_ENGINES = ["claude-code", "codex", "antigravity", "deepseek"] as const;

export function toAgentKind(engine?: string | null): AgentKind {
  switch ((engine ?? "").toLowerCase()) {
    case "claude-code":
    case "claude":
      return "claude_code";
    case "antigravity":
      return "antigravity";
    case "deepseek":
      return "deepseek";
    case "gemini-cli":
    case "gemini":
      return "gemini_cli";
    case "qwen-code":
      return "qwen";
    case "kimi-cli":
      return "kimi";
    case "opencode":
      return "opencode";
    case "pi":
      return "pi";
    default:
      return "codex";
  }
}

export function engineColor(engine?: string | null): string {
  switch ((engine ?? "").toLowerCase()) {
    case "claude-code":
    case "claude_code":
      return "#d97757";
    case "codex":
      return "#10a37f";
    case "antigravity":
      return "#2fc26b";
    case "deepseek":
      return "#4d8eff";
    case "gemini-cli":
    case "gemini_cli":
      return "#8b7cf8";
    case "user":
      return "#2589ff";
    default:
      return "#7892a8";
  }
}

export function engineModels(engine?: string | null): { id: string; label: string }[] {
  switch ((engine ?? "").toLowerCase()) {
    case "claude-code":
      return [
        { id: "", label: "默认 (Opus / Sonnet)" },
        { id: "claude-opus-4-1", label: "Claude Opus" },
        { id: "claude-sonnet-4-5", label: "Claude Sonnet" },
        { id: "claude-haiku-4-5", label: "Claude Haiku" },
      ];
    case "codex":
      return [
        { id: "", label: "默认 (Codex)" },
        { id: "gpt-5.3-codex", label: "GPT-5.3 Codex" },
        { id: "gpt-5.2-codex", label: "GPT-5.2 Codex" },
        { id: "o4-mini", label: "o4-mini" },
      ];
    case "gemini-cli":
      return [
        { id: "", label: "默认 (Gemini)" },
        { id: "gemini-2.5-pro", label: "Gemini 2.5 Pro" },
        { id: "gemini-2.5-flash", label: "Gemini 2.5 Flash" },
      ];
    default:
      return [{ id: "", label: "默认" }];
  }
}
