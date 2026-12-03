import { useEffect, useState, type ReactNode } from "react";
import { Sparkles, Zap } from "lucide-react";
import { api } from "../../api";
import { useI18n } from "../../i18n";
import type { GlowMode } from "../../types";
import type { HudSnapshotEx } from "../../screenTypes";
import { SettingsCard } from "./settingsShared";

export type GlowStyleId = "blur" | "dots" | "ascii" | "blocks" | "braille" | "binary";
export type GlowEffectId = "breathe" | "flow" | "scan" | "ripple" | "shimmer" | "boot";
export type PulseOriginId = "left" | "right" | "top" | "bottom" | "center";

export interface GlowPreviewRenderProps {
  style: GlowStyleId;
  effect: GlowEffectId;
  color: string;
  secondaryColor: string;
  active: boolean;
  reducedMotion: boolean;
  pulseSeq: number;
  pulseOrigin: PulseOriginId;
}

export interface GlowStudioPaneProps {
  snapshot: HudSnapshotEx;
  glowStyle: GlowStyleId;
  glowEffect: GlowEffectId;
  onChangeGlowVisuals: (style: GlowStyleId, effect: GlowEffectId) => void;
  renderGlowPreview?: (props: GlowPreviewRenderProps) => ReactNode;
  onToast: (msg: string) => void;
}

const STYLE_ITEMS: Array<{ id: GlowStyleId; glyph: string }> = [
  { id: "blur", glyph: "◎" },
  { id: "dots", glyph: "•••" },
  { id: "ascii", glyph: "#*+" },
  { id: "blocks", glyph: "▓▒░" },
  { id: "braille", glyph: "⠿⣿" },
  { id: "binary", glyph: "101" },
];

const EFFECT_ITEMS: GlowEffectId[] = [
  "breathe",
  "flow",
  "scan",
  "ripple",
  "shimmer",
  "boot",
];

const PREVIEW_STATES = [
  { id: "working", color: "#38bdf8", secondary: "#818cf8" },
  { id: "waiting", color: "#f59e0b", secondary: "#fb923c" },
  { id: "danger", color: "#fb7185", secondary: "#f43f5e" },
  { id: "healthy", color: "#34d399", secondary: "#22d3ee" },
] as const;

export function GlowStudioPane({
  snapshot,
  glowStyle,
  glowEffect,
  onChangeGlowVisuals,
  renderGlowPreview,
  onToast,
}: GlowStudioPaneProps) {
  const { t } = useI18n();
  const cfg = snapshot.config;
  const [previewStateIdx, setPreviewStateIdx] = useState(0);
  const [pulseOrigin, setPulseOrigin] = useState<PulseOriginId>("top");
  const [pulseSeq, setPulseSeq] = useState(0);
  const [warnPct, setWarnPct] = useState(String(cfg.glow_warn_pct));
  const [dangerPct, setDangerPct] = useState(String(cfg.glow_danger_pct));

  useEffect(() => {
    setWarnPct(String(cfg.glow_warn_pct));
    setDangerPct(String(cfg.glow_danger_pct));
  }, [cfg.glow_warn_pct, cfg.glow_danger_pct]);

  const activePreview = PREVIEW_STATES[previewStateIdx] ?? PREVIEW_STATES[0];

  const applyThresholds = async () => {
    const w = Number.parseInt(warnPct, 10);
    const d = Number.parseInt(dangerPct, 10);
    if (Number.isNaN(w) || Number.isNaN(d)) return;
    await api.updateAppearance({ glow_warn_pct: w, glow_danger_pct: d });
    onToast(t("rules.apply_thresholds"));
  };

  return (
    <div className="space-y-4">
      {/* Interactive Edge Glow Stage */}
      <SettingsCard
        title={t("settings.glow_preview_title")}
        description={t("settings.glow_preview_desc")}
        action={
          <button
            type="button"
            onClick={() => setPulseSeq((n) => n + 1)}
            className="inline-flex items-center gap-1.5 rounded-lg bg-sky-500/90 hover:bg-sky-400 px-3 py-1.5 text-[11.5px] font-semibold text-slate-950 transition cursor-pointer"
          >
            <Zap className="h-3.5 w-3.5" />
            {t("settings.glow_test_pulse")}
          </button>
        }
      >
        <div
          className="relative flex h-44 w-full items-center justify-center rounded-2xl border p-6"
          style={{
            backgroundColor: "#050814",
            borderColor: "rgba(100, 116, 139, 0.35)",
          }}
        >
          <div className="relative flex min-w-[270px] items-center justify-center">
            {renderGlowPreview ? (
              <div className="pointer-events-none absolute inset-0 z-0">
                {renderGlowPreview({
                  style: glowStyle,
                  effect: glowEffect,
                  color: activePreview.color,
                  secondaryColor: activePreview.secondary,
                  active: true,
                  reducedMotion: cfg.motion_level === "reduced",
                  pulseSeq,
                  pulseOrigin,
                })}
              </div>
            ) : (
              <div
                className="pointer-events-none absolute inset-0 z-0 rounded-2xl transition-all duration-300"
                style={{
                  boxShadow: `0 0 28px ${activePreview.color}88`,
                }}
              />
            )}
            <div
              className="relative z-10 flex w-full flex-col items-center gap-1 rounded-2xl border px-6 py-3.5 backdrop-blur-md"
              style={{
                backgroundColor: "rgba(15, 23, 42, 0.92)",
                borderColor: "rgba(148, 163, 184, 0.25)",
                color: "#f1f5f9",
              }}
            >
              <div
                className="flex items-center gap-1.5 text-xs font-semibold"
                style={{ color: "#f8fafc" }}
              >
                <Sparkles className="h-3.5 w-3.5 text-sky-400" />
                <span>
                  {t(`settings.glow_style_${glowStyle}`)} × {t(`settings.glow_effect_${glowEffect}`)}
                </span>
              </div>
              <span className="text-[10.5px]" style={{ color: "#94a3b8" }}>
                {t("settings.glow_stage_caption")}
              </span>
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div className="flex items-center gap-1.5">
            {PREVIEW_STATES.map((st, idx) => (
              <button
                key={st.id}
                type="button"
                onClick={() => setPreviewStateIdx(idx)}
                className={`inline-flex items-center gap-1.5 rounded-lg border px-2 py-1 text-[11px] cursor-pointer ${
                  previewStateIdx === idx
                    ? "border-sky-400/60 bg-sky-500/15 font-medium"
                    : "border-slate-700/60 bg-slate-900/40 text-slate-400"
                }`}
                style={previewStateIdx === idx ? { color: "var(--hud-text)" } : undefined}
              >
                <span
                  className="h-2 w-2 rounded-full"
                  style={{ backgroundColor: st.color }}
                />
                {t(`settings.glow_state_${st.id}`)}
              </button>
            ))}
          </div>
          <div className="flex items-center gap-1 text-[10.5px]">
            <span style={{ color: "var(--hud-text-muted)" }}>
              {t("settings.glow_pulse_origin")}
            </span>
            {(["top", "left", "right", "bottom", "center"] as PulseOriginId[]).map((org) => (
              <button
                key={org}
                type="button"
                onClick={() => {
                  setPulseOrigin(org);
                  setPulseSeq((n) => n + 1);
                }}
                className={`rounded-md px-1.5 py-0.5 cursor-pointer ${
                  pulseOrigin === org
                    ? "bg-sky-500/20 text-sky-400 font-medium"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                {t(`settings.origin_${org}`)}
              </button>
            ))}
          </div>
        </div>
      </SettingsCard>

      {/* 6 Material Styles */}
      <SettingsCard
        title={t("settings.glow_style_title")}
        description={t("settings.glow_style_desc")}
      >
        <div className="grid grid-cols-3 gap-2">
          {STYLE_ITEMS.map((item) => {
            const active = glowStyle === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onChangeGlowVisuals(item.id, glowEffect)}
                className={`flex items-center justify-between rounded-xl border px-3 py-2.5 text-left transition cursor-pointer ${
                  active
                    ? "border-sky-400/70 bg-sky-500/15 ring-1 ring-sky-400/30"
                    : "border-slate-700/60 bg-slate-900/35 hover:border-slate-600"
                }`}
              >
                <span
                  className="text-[12px] font-medium"
                  style={{ color: "var(--hud-text)" }}
                >
                  {t(`settings.glow_style_${item.id}`)}
                </span>
                <span className="font-mono text-[11px] text-sky-400">{item.glyph}</span>
              </button>
            );
          })}
        </div>
      </SettingsCard>

      {/* 6 Motion Effects */}
      <SettingsCard
        title={t("settings.glow_effect_title")}
        description={t("settings.glow_effect_desc")}
      >
        <div className="grid grid-cols-3 gap-2">
          {EFFECT_ITEMS.map((eff) => {
            const active = glowEffect === eff;
            return (
              <button
                key={eff}
                type="button"
                onClick={() => onChangeGlowVisuals(glowStyle, eff)}
                className={`rounded-xl border px-3 py-2 text-[12px] font-medium transition cursor-pointer ${
                  active
                    ? "border-sky-400/70 bg-sky-500/15 text-sky-400 ring-1 ring-sky-400/30"
                    : "border-slate-700/60 bg-slate-900/35 text-slate-400 hover:border-slate-600"
                }`}
              >
                {t(`settings.glow_effect_${eff}`)}
              </button>
            );
          })}
        </div>
      </SettingsCard>

      {/* Glow Mode & Quota Thresholds */}
      <SettingsCard
        title={t("rules.glow_mode")}
        description={t("settings.glow_thresholds_desc")}
      >
        <div className="grid grid-cols-3 gap-2">
          {(
            [
              ["hybrid", t("rules.glow_hybrid")],
              ["status", t("rules.glow_status")],
              ["quota", t("rules.glow_quota")],
            ] as [GlowMode, string][]
          ).map(([mode, label]) => (
            <button
              key={mode}
              type="button"
              onClick={() => void api.updateAppearance({ glow_mode: mode })}
              className={`rounded-xl border px-3 py-1.5 text-[11.5px] font-medium transition cursor-pointer ${
                cfg.glow_mode === mode
                  ? "border-sky-400/70 bg-sky-500/15 text-sky-400"
                  : "border-slate-700/60 bg-slate-900/40 text-slate-400 hover:border-slate-600"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="flex flex-wrap items-end gap-3 pt-1">
          <label className="space-y-1 text-[11.5px]">
            <span className="block" style={{ color: "var(--hud-text-muted)" }}>
              {t("rules.warn_pct")}
            </span>
            <input
              type="number"
              min={10}
              max={95}
              value={warnPct}
              onChange={(e) => setWarnPct(e.target.value)}
              className="w-24 rounded-lg border border-slate-700 bg-slate-950/70 px-2.5 py-1.5 text-[12px] tabular-nums text-slate-100"
            />
          </label>
          <label className="space-y-1 text-[11.5px]">
            <span className="block" style={{ color: "var(--hud-text-muted)" }}>
              {t("rules.danger_pct")}
            </span>
            <input
              type="number"
              min={20}
              max={100}
              value={dangerPct}
              onChange={(e) => setDangerPct(e.target.value)}
              className="w-24 rounded-lg border border-slate-700 bg-slate-950/70 px-2.5 py-1.5 text-[12px] tabular-nums text-slate-100"
            />
          </label>
          <button
            type="button"
            onClick={() => void applyThresholds()}
            className="rounded-lg bg-sky-500/90 hover:bg-sky-400 px-3.5 py-1.5 text-[11.5px] font-semibold text-slate-950 cursor-pointer"
          >
            {t("rules.apply_thresholds")}
          </button>
        </div>
      </SettingsCard>
    </div>
  );
}
