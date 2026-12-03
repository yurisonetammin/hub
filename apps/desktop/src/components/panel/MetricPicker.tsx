import { useI18n } from "../../i18n";
import {
  PANEL_MEASURES,
  getPanelPalette,
  type PanelMeasure,
} from "./panelTheme";

export interface MetricAvailability {
  selectable: boolean;
  hint: string;
}

/**
 * Per-provider top-right 5-button icon switcher matching Agent HUD 0.7.1:
 * `%` Quota, `Flame` Burn rate, `Gauge` Reply rate, `Sigma` Consumed tokens, `$` Est. cost.
 */
export function MetricPicker({
  selected,
  onSelect,
  light,
  availability,
}: {
  selected: PanelMeasure;
  onSelect: (measure: PanelMeasure) => void;
  light: boolean;
  availability: Record<PanelMeasure, MetricAvailability>;
}) {
  const { t } = useI18n();
  const colors = getPanelPalette(light);

  return (
    <div
      role="group"
      aria-label={t("hover.metric_quota")}
      className="inline-flex shrink-0 items-center gap-0.5"
    >
      {PANEL_MEASURES.map(({ key, labelKey, icon: Icon }) => {
        const status = availability[key];
        const title = t(labelKey);
        const tooltip = status.hint ? `${title} · ${status.hint}` : title;
        const active = selected === key;

        return (
          <button
            key={key}
            type="button"
            disabled={!status.selectable}
            aria-label={title}
            aria-pressed={active}
            title={tooltip}
            onClick={(e) => {
              e.stopPropagation();
              if (status.selectable) onSelect(key);
            }}
            className="inline-flex items-center justify-center border-0 transition-colors duration-120"
            style={{
              width: 20,
              height: 18,
              borderRadius: 5,
              padding: 0,
              cursor: status.selectable ? "pointer" : "default",
              opacity: status.selectable ? 1 : 0.3,
              color: active ? colors.text : colors.tertiary,
              background: active ? colors.selected : "transparent",
            }}
          >
            <Icon
              style={{ width: 10, height: 10 }}
              strokeWidth={key === "burn" ? 2.4 : 2}
              fill={key === "burn" && active ? "currentColor" : "none"}
            />
          </button>
        );
      })}
    </div>
  );
}
