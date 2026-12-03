import type { ReactNode } from "react";
import type { ResolvedLanguage } from "../../i18n";

export {
  CollapsibleCard,
  MintSwitch,
  ReorderButtons,
  SegmentedControl,
  SettingsSwitchRow,
  SettingsToggleRow,
  SliderRow,
} from "./settingsControls";

export interface LocalizedText {
  zh: string;
  en: string;
  ja?: string;
}

export function pickText(lang: ResolvedLanguage, copy: LocalizedText): string {
  if (lang === "zh-CN") return copy.zh;
  if (lang === "ja") return copy.ja ?? copy.en;
  return copy.en;
}

export function SettingsSection({
  title,
  description,
  action,
  footer,
  plain = false,
  children,
}: {
  title?: string;
  description?: string;
  action?: ReactNode;
  footer?: ReactNode;
  plain?: boolean;
  children: ReactNode;
}) {
  return (
    <section className="space-y-2">
      {(title || action) && (
        <div className="flex items-end justify-between gap-3 px-1">
          <div className="min-w-0">
            {title && (
              <h2
                className="text-[13px] font-semibold leading-[18px]"
                style={{ color: "var(--hud-text)" }}
              >
                {title}
              </h2>
            )}
            {description && (
              <p
                className="mt-0.5 text-[11px] leading-[15px]"
                style={{ color: "var(--hud-text-muted)" }}
              >
                {description}
              </p>
            )}
          </div>
          {action && <div className="shrink-0">{action}</div>}
        </div>
      )}
      {plain ? (
        children
      ) : (
        <div
          className="hud-settings-card overflow-hidden divide-y"
          style={{ borderColor: "var(--hud-card-border)" }}
        >
          {children}
        </div>
      )}
      {footer && (
        <div
          className="px-1 text-[11px] leading-[15px]"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {footer}
        </div>
      )}
    </section>
  );
}

/** Legacy card wrapper updated to Agent HUD 0.7.1 `.hud-settings-card` tokens. */
export function SettingsCard({
  title,
  description,
  action,
  children,
}: {
  title?: string;
  description?: string;
  action?: ReactNode;
  children: ReactNode;
}) {
  return (
    <SettingsSection title={title} description={description} action={action}>
      <div className="p-3.5 space-y-3">{children}</div>
    </SettingsSection>
  );
}

export function SettingsRow({
  title,
  subtitle,
  icon,
  tag,
  below,
  muted = false,
  children,
}: {
  title: ReactNode;
  subtitle?: ReactNode;
  icon?: ReactNode;
  tag?: ReactNode;
  below?: ReactNode;
  muted?: boolean;
  children?: ReactNode;
}) {
  return (
    <div
      className="px-3.5 py-2.5 flex flex-col justify-center gap-2 min-h-[44px]"
      style={{ borderColor: "var(--hud-border-subtle)" }}
    >
      <div className="flex items-center justify-between gap-4 min-w-0">
        <div className="flex items-center gap-2.5 min-w-0 flex-1">
          {icon && (
            <span className="inline-flex h-5 w-5 shrink-0 items-center justify-center">
              {icon}
            </span>
          )}
          <div className="min-w-0 flex-1">
            <div
              className="flex items-center gap-1.5 text-[13px] leading-[18px]"
              style={{
                color: muted ? "var(--hud-text-muted)" : "var(--hud-text)",
              }}
            >
              <span className="truncate">{title}</span>
              {tag && (
                <span
                  className="shrink-0 rounded px-1.5 py-0.2 text-[10px] font-medium"
                  style={{
                    backgroundColor: "var(--hud-surface-muted)",
                    color: "var(--hud-text-muted)",
                  }}
                >
                  {tag}
                </span>
              )}
            </div>
            {subtitle && (
              <div
                className="mt-0.5 text-[11px] leading-[15px]"
                style={{ color: "var(--hud-text-muted)" }}
              >
                {subtitle}
              </div>
            )}
          </div>
        </div>
        {children !== undefined && children !== null && children !== false && (
          <div className="flex shrink-0 items-center justify-end gap-2">
            {children}
          </div>
        )}
      </div>
      {below && <div className="min-w-0">{below}</div>}
    </div>
  );
}

export function SettingsStatusPill({
  tone = "neutral",
  children,
}: {
  tone?: "green" | "blue" | "amber" | "red" | "neutral";
  children: ReactNode;
}) {
  const styles: Record<string, { color: string; bg: string }> = {
    green: { color: "var(--hud-mint)", bg: "rgba(50, 213, 131, 0.14)" },
    blue: { color: "var(--hud-accent)", bg: "var(--hud-accent-soft)" },
    amber: { color: "#f59e0b", bg: "rgba(245, 158, 11, 0.14)" },
    red: { color: "var(--hud-destructive)", bg: "rgba(255, 69, 58, 0.14)" },
    neutral: { color: "var(--hud-text-muted)", bg: "var(--hud-surface-muted)" },
  };
  const s = styles[tone] ?? styles.neutral;
  return (
    <span
      className="inline-flex shrink-0 items-center rounded-full px-2 py-0.5 text-[10.5px] font-medium whitespace-nowrap"
      style={{ color: s.color, backgroundColor: s.bg }}
    >
      {children}
    </span>
  );
}

export function formatKeyEventToShortcut(
  e: React.KeyboardEvent<HTMLInputElement>,
): string | null {
  const ignored = ["Control", "Shift", "Alt", "Meta", "Process"];
  if (ignored.includes(e.key)) return null;

  const mods: string[] = [];
  if (e.ctrlKey) mods.push("Ctrl");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (e.metaKey) mods.push("Win");
  if (mods.length === 0) return null;

  let key = e.key;
  if (key === " ") key = "Space";
  else if (key.length === 1) key = key.toUpperCase();
  else if (key.startsWith("Arrow")) key = key.slice(5);
  return [...mods, key].join("+");
}
