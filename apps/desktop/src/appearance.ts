import { useEffect, useState } from "react";
import type { ThemePreset } from "./types";

export type AppearanceMode = "system" | "dark" | "light";
export type ResolvedAppearance = "dark" | "light";

export interface AppearancePalette {
  bg: string;
  surface: string;
  surfaceElevated: string;
  surfaceMuted: string;
  border: string;
  borderSubtle: string;
  text: string;
  textSecondary: string;
  textMuted: string;
  accent: string;
  accentSoft: string;
  shadow: string;
  notchBg: string;
  notchBorder: string;
}

const DARK_PALETTE: AppearancePalette = {
  bg: "#282828",
  surface: "rgba(28, 28, 30, 0.88)",
  surfaceElevated: "rgba(44, 44, 46, 0.90)",
  surfaceMuted: "rgba(255, 255, 255, 0.06)",
  border: "rgba(255, 255, 255, 0.12)",
  borderSubtle: "rgba(255, 255, 255, 0.07)",
  text: "#f5f5f7",
  textSecondary: "#d1d1d6",
  textMuted: "#98989d",
  accent: "#0a84ff",
  accentSoft: "rgba(10, 132, 255, 0.16)",
  shadow: "0 18px 42px rgba(0, 0, 0, 0.52)",
  notchBg: "rgba(11, 11, 12, 0.96)",
  notchBorder: "rgba(255, 255, 255, 0.14)",
};

const LIGHT_PALETTE: AppearancePalette = {
  bg: "#f5f5f7",
  surface: "rgba(255, 255, 255, 0.90)",
  surfaceElevated: "#ffffff",
  surfaceMuted: "rgba(0, 0, 0, 0.04)",
  border: "rgba(0, 0, 0, 0.09)",
  borderSubtle: "rgba(0, 0, 0, 0.06)",
  text: "#1d1d1f",
  textSecondary: "#3a3a3c",
  textMuted: "#6e6e73",
  accent: "#007aff",
  accentSoft: "rgba(0, 122, 255, 0.12)",
  shadow: "0 14px 36px rgba(0, 0, 0, 0.12)",
  notchBg: "rgba(245, 245, 247, 0.94)",
  notchBorder: "rgba(0, 0, 0, 0.10)",
};

const PRESET_ACCENTS: Record<ThemePreset, { dark: string; light: string }> = {
  obsidian: { dark: "#0a84ff", light: "#007aff" },
  cyber: { dark: "#22d3ee", light: "#0891b2" },
  slate: { dark: "#98989d", light: "#6e6e73" },
  warm: { dark: "#f59e0b", light: "#d97706" },
};

const LIGHT_PRESET_RGB: Record<ThemePreset, { rgb: string; border: string }> = {
  obsidian: { rgb: "245, 245, 247", border: "rgba(0, 0, 0, 0.10)" },
  cyber: { rgb: "240, 249, 252", border: "rgba(8, 145, 178, 0.28)" },
  slate: { rgb: "242, 242, 247", border: "rgba(0, 0, 0, 0.10)" },
  warm: { rgb: "252, 249, 244", border: "rgba(217, 119, 6, 0.28)" },
};

const MEDIA_QUERY = "(prefers-color-scheme: dark)";

export function detectSystemAppearance(): ResolvedAppearance {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return "dark";
  }
  return window.matchMedia(MEDIA_QUERY).matches ? "dark" : "light";
}

export function resolveAppearance(
  mode?: AppearanceMode | string | null,
  system?: ResolvedAppearance,
): ResolvedAppearance {
  if (mode === "dark" || mode === "light") return mode;
  return system ?? detectSystemAppearance();
}

export function lightPresetSurface(
  theme: ThemePreset,
  opacity: number,
  bounds: readonly [number, number] = [0.72, 0.98],
): { bg: string; border: string } {
  const token = LIGHT_PRESET_RGB[theme] ?? LIGHT_PRESET_RGB.obsidian;
  const clamped = Math.max(bounds[0], Math.min(bounds[1], opacity));
  return {
    bg: `rgba(${token.rgb}, ${clamped})`,
    border: token.border,
  };
}

export function getAppearancePalette(
  resolved: ResolvedAppearance,
  theme: ThemePreset = "obsidian",
): AppearancePalette {
  const base = resolved === "light" ? LIGHT_PALETTE : DARK_PALETTE;
  const accent = (PRESET_ACCENTS[theme] ?? PRESET_ACCENTS.obsidian)[resolved];
  return { ...base, accent };
}

export function applyAppearance(
  resolved: ResolvedAppearance,
  theme: ThemePreset = "obsidian",
): void {
  if (typeof document === "undefined") return;
  const root = document.documentElement;
  const palette = getAppearancePalette(resolved, theme);

  root.dataset.appearance = resolved;
  root.style.colorScheme = resolved;
  root.style.setProperty("--hud-bg", palette.bg);
  root.style.setProperty("--hud-surface", palette.surface);
  root.style.setProperty("--hud-surface-elevated", palette.surfaceElevated);
  root.style.setProperty("--hud-surface-muted", palette.surfaceMuted);
  root.style.setProperty("--hud-border", palette.border);
  root.style.setProperty("--hud-border-subtle", palette.borderSubtle);
  root.style.setProperty("--hud-text", palette.text);
  root.style.setProperty("--hud-text-secondary", palette.textSecondary);
  root.style.setProperty("--hud-text-muted", palette.textMuted);
  root.style.setProperty("--hud-accent", palette.accent);
  root.style.setProperty("--hud-accent-soft", palette.accentSoft);
  root.style.setProperty("--hud-shadow", palette.shadow);
  root.style.setProperty("--hud-notch-bg", palette.notchBg);
  root.style.setProperty("--hud-notch-border", palette.notchBorder);
}

export function useAppearance(
  mode?: AppearanceMode | string | null,
  theme: ThemePreset = "obsidian",
): ResolvedAppearance {
  const [system, setSystem] = useState<ResolvedAppearance>(() =>
    detectSystemAppearance(),
  );

  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
      return;
    }
    const mq = window.matchMedia(MEDIA_QUERY);
    const update = () => setSystem(mq.matches ? "dark" : "light");
    update();

    if (typeof mq.addEventListener === "function") {
      mq.addEventListener("change", update);
      return () => mq.removeEventListener("change", update);
    }
    mq.addListener(update);
    return () => mq.removeListener(update);
  }, []);

  const resolved = resolveAppearance(mode, system);

  useEffect(() => {
    applyAppearance(resolved, theme);
  }, [resolved, theme]);

  return resolved;
}
