import { api } from "../../../api";
import type { AppearanceMode, ResolvedAppearance } from "../../../appearance";
import { useI18n, type ResolvedLanguage } from "../../../i18n";
import type { HudSnapshotEx } from "../../../screenTypes";
import type { HudMode, UsageStyle, VisualConfigPatch } from "../../../types";
import {
  SegmentedControl,
  SettingsRow,
  SettingsSection,
  SettingsSwitchRow,
  SliderRow,
  pickText,
} from "../settingsShared";
import { SmallHUDPreview } from "./SmallHUDPreview";
import {
  DOCK_OPACITY_MAX,
  DOCK_OPACITY_MIN,
  resolveDockOpacity,
  useDockOpacity,
} from "./dockOpacity";

function usageStyleSubtitle(style: UsageStyle, lang: ResolvedLanguage): string {
  switch (style) {
    case "rings":
      return pickText(lang, {
        zh: "每个窗口一圈年轮环绕图标，主窗口在最外圈。",
        en: "One concentric ring per window around the logo, outermost first.",
        ja: "ウィンドウごとに同心円リングをロゴ周囲に表示します。",
      });
    case "segments":
      return pickText(lang, {
        zh: "图标外一圈圆环，按窗口切分成多段弧线。",
        en: "A single ring around the logo, split into segments per window.",
        ja: "ロゴ周囲の1つのリングをウィンドウごとに分割表示します。",
      });
    case "bars":
      return pickText(lang, {
        zh: "图标旁堆叠微型进度条，主窗口位于最上方。",
        en: "Compact stacked progress bars beside each logo.",
        ja: "ロゴの横にコンパクトなバーを重ねて表示します。",
      });
    case "numbers":
      return pickText(lang, {
        zh: "在图标旁直接显示最紧张窗口的百分比数字。",
        en: "Shows the tightest window's percentage beside each logo.",
        ja: "ロゴの横に最も使用率の高いウィンドウの数値を表示します。",
      });
  }
}

export function HudSection({
  snapshot,
  resolvedAppearance,
}: {
  snapshot: HudSnapshotEx;
  resolvedAppearance: ResolvedAppearance;
}) {
  const { t, resolvedLang } = useI18n();
  const cfg = snapshot.config;

  const hudMode: HudMode = cfg.hud_mode ?? "simple";
  const usageStyle: UsageStyle = cfg.usage_style ?? "segments";
  const appearance: AppearanceMode = cfg.appearance ?? "system";
  const markSize = cfg.mark_size ?? 22;
  const logoSpacing = cfg.logo_spacing ?? 10;
  const ringWidth = cfg.ring_width ?? 1.5;
  const greyNumbers = cfg.grey_numbers ?? false;
  const greyNumberOpacity = cfg.grey_number_opacity ?? 0.65;
  const shortestFirst = cfg.shortest_window_first ?? false;
  const separatesAgents = cfg.separates_agents ?? false;
  const surfaceOpacity = cfg.surface_opacity ?? 0.92;
  const [dockOpacity, setDockOpacity] = useDockOpacity();

  const patchVisual = (patch: VisualConfigPatch) => {
    void api.updateVisualConfig(patch);
  };

  const modeSubtitle =
    hudMode === "notch"
      ? pickText(resolvedLang, {
          zh: "贴合顶部居中的刘海形态，向下平滑展开面板。",
          en: "Centered top-edge notch island that expands downward.",
          ja: "画面上部中央に固定され下へ展開するノッチ型。",
        })
      : pickText(resolvedLang, {
          zh: "小巧悬浮的极简条，支持停靠屏幕四边。",
          en: "Compact floating strip dockable to any screen edge.",
          ja: "四辺どこにでもドックできるシンプルなフローティングバー。",
        });

  return (
    <SettingsSection
      title="HUD"
      footer={pickText(resolvedLang, {
        zh: "在屏幕上直接拖动 HUD 即可调整停靠位置。",
        en: "Drag the HUD directly on screen to reposition it.",
        ja: "画面上で HUD をドラッグして位置を調整できます。",
      })}
    >
      <SmallHUDPreview
        snapshot={snapshot}
        resolvedAppearance={resolvedAppearance}
      />

      <SettingsRow title={t("hud.mode")} subtitle={modeSubtitle}>
        <SegmentedControl<HudMode>
          ariaLabel={t("hud.mode")}
          value={hudMode}
          options={[
            ["notch", t("hud.mode_notch")],
            ["simple", t("hud.mode_simple")],
          ]}
          onChange={(mode) => patchVisual({ hud_mode: mode })}
        />
      </SettingsRow>

      <SliderRow
        label={t("hud.size")}
        value={markSize}
        min={16}
        max={60}
        step={1}
        formatValue={(v) => `${Math.round(v)} pt`}
        onChange={(v) => patchVisual({ mark_size: Math.round(v) })}
      />

      <SliderRow
        label={t("hud.logo_spacing")}
        value={logoSpacing}
        min={2}
        max={32}
        step={1}
        formatValue={(v) => `${Math.round(v)} pt`}
        onChange={(v) => patchVisual({ logo_spacing: Math.round(v) })}
      />

      <SettingsRow
        title={t("hud.usage_style")}
        subtitle={usageStyleSubtitle(usageStyle, resolvedLang)}
      >
        <SegmentedControl<UsageStyle>
          ariaLabel={t("hud.usage_style")}
          value={usageStyle}
          options={[
            ["rings", t("hud.usage_rings")],
            ["segments", t("hud.usage_segments")],
            ["bars", t("hud.usage_bars")],
            ["numbers", t("hud.usage_numbers")],
          ]}
          onChange={(style) => patchVisual({ usage_style: style })}
        />
      </SettingsRow>

      {usageStyle !== "numbers" && (
        <SliderRow
          label={t("hud.ring_thickness")}
          value={ringWidth}
          min={1.0}
          max={4.0}
          step={0.5}
          formatValue={(v) => `${v.toFixed(1)} pt`}
          onChange={(v) => patchVisual({ ring_width: v })}
        />
      )}

      {usageStyle === "numbers" && (
        <>
          <SettingsSwitchRow
            label={t("hud.toggle_muted_numbers")}
            checked={greyNumbers}
            onChange={(next) => patchVisual({ grey_numbers: next })}
          />
          {greyNumbers && (
            <SliderRow
              label={pickText(resolvedLang, {
                zh: "数字不透明度",
                en: "Number opacity",
                ja: "数値の不透明度",
              })}
              value={greyNumberOpacity}
              min={0.25}
              max={1.0}
              step={0.05}
              formatValue={(v) => `${Math.round(v * 100)}%`}
              onChange={(v) => patchVisual({ grey_number_opacity: v })}
            />
          )}
          <SettingsSwitchRow
            label={t("hud.toggle_short_window_first")}
            description={pickText(resolvedLang, {
              zh: "在图标旁优先显示重置周期最短的额度窗口。",
              en: "Prefer the shortest reset window's percentage beside each logo.",
              ja: "最もリセット周期が短いウィンドウの使用率を優先表示します。",
            })}
            checked={shortestFirst}
            onChange={(next) => patchVisual({ shortest_window_first: next })}
          />
        </>
      )}

      <SettingsSwitchRow
        label={t("hud.toggle_hover_expand")}
        description={pickText(resolvedLang, {
          zh: "悬停某个智能体图标时，面板仅聚焦展开该智能体。",
          en: "Hovering a logo opens the panel focused on that agent only.",
          ja: "ロゴにホバーするとそのエージェントだけを展開します。",
        })}
        checked={separatesAgents}
        onChange={(next) => patchVisual({ separates_agents: next })}
      />

      <SettingsRow title={t("settings.appearance_mode_title")}>
        <SegmentedControl<AppearanceMode>
          ariaLabel={t("settings.appearance_mode_title")}
          value={appearance}
          options={[
            ["system", t("settings.appearance_system")],
            ["light", t("settings.appearance_light")],
            ["dark", t("settings.appearance_dark")],
          ]}
          onChange={(mode) => patchVisual({ appearance: mode })}
        />
      </SettingsRow>

      <SliderRow
        label={t("hud.transparency")}
        value={surfaceOpacity}
        min={0.6}
        max={1.0}
        step={0.02}
        formatValue={(v) => `${Math.round(v * 100)}%`}
        onChange={(v) => patchVisual({ surface_opacity: v })}
      />

      <SliderRow
        label={t("hud.dock_transparency")}
        subtitle={
          dockOpacity === null
            ? t("hud.dock_transparency_inherit")
            : t("hud.dock_transparency_independent")
        }
        value={resolveDockOpacity(dockOpacity, surfaceOpacity)}
        min={DOCK_OPACITY_MIN}
        max={DOCK_OPACITY_MAX}
        step={0.02}
        formatValue={(v) => `${Math.round(v * 100)}%`}
        onChange={(v) => setDockOpacity(v)}
      />

      <SettingsRow
        title={t("hud.dock_transparency_reset")}
        subtitle={t("hud.dock_transparency_reset_hint")}
      >
        <button
          type="button"
          disabled={dockOpacity === null}
          onClick={() => setDockOpacity(null)}
          className="rounded-md border px-2.5 py-1 text-[11px] transition hover:opacity-90 disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
          style={{
            borderColor: "var(--hud-border)",
            backgroundColor: "var(--hud-card)",
            color: "var(--hud-text-secondary)",
          }}
        >
          {t("hud.dock_transparency_reset")}
        </button>
      </SettingsRow>
    </SettingsSection>
  );
}
