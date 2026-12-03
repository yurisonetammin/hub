import { useId, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight, ChevronUp } from "lucide-react";
import { SettingsRow } from "./settingsShared";

export function MintSwitch({
  checked,
  onChange,
  disabled = false,
  ariaLabel,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  ariaLabel?: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      data-checked={checked ? "true" : "false"}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className="hud-switch-mint disabled:opacity-45 disabled:cursor-not-allowed"
    >
      <span className="hud-switch-thumb" />
    </button>
  );
}

export function SettingsSwitchRow({
  label,
  description,
  checked,
  onChange,
  disabled = false,
  extra,
}: {
  label: string;
  description?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  extra?: ReactNode;
}) {
  return (
    <SettingsRow title={label} subtitle={description} muted={disabled}>
      {extra}
      <MintSwitch
        checked={checked}
        onChange={onChange}
        disabled={disabled}
        ariaLabel={label}
      />
    </SettingsRow>
  );
}

export function SettingsToggleRow({
  label,
  description,
  checked,
  onToggle,
  extra,
}: {
  label: string;
  description?: string;
  checked: boolean;
  onToggle: () => void;
  extra?: ReactNode;
  accentClass?: string;
}) {
  return (
    <SettingsSwitchRow
      label={label}
      description={description}
      checked={checked}
      onChange={() => onToggle()}
      extra={extra}
    />
  );
}

export function SegmentedControl<T extends string>({
  value,
  options,
  onChange,
  ariaLabel,
}: {
  value: T;
  options: ReadonlyArray<readonly [T, string]>;
  onChange: (value: T) => void;
  ariaLabel?: string;
}) {
  return (
    <div role="group" aria-label={ariaLabel} className="hud-segmented">
      {options.map(([optValue, optLabel]) => {
        const active = value === optValue;
        return (
          <button
            key={optValue}
            type="button"
            aria-pressed={active}
            data-active={active ? "true" : "false"}
            onClick={() => onChange(optValue)}
            className="cursor-pointer whitespace-nowrap"
          >
            {optLabel}
          </button>
        );
      })}
    </div>
  );
}

export function SliderRow({
  label,
  subtitle,
  value,
  min,
  max,
  step = 1,
  formatValue,
  onChange,
}: {
  label: string;
  subtitle?: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  formatValue: (v: number) => string;
  onChange: (v: number) => void;
}) {
  return (
    <div
      className="px-3.5 py-2.5 flex flex-col justify-center gap-1 min-h-[44px]"
      style={{ borderColor: "var(--hud-border-subtle)" }}
    >
      <div className="flex items-center gap-3">
        <span
          className="w-32 shrink-0 text-[13px] leading-[18px]"
          style={{ color: "var(--hud-text)" }}
        >
          {label}
        </span>
        <input
          type="range"
          min={min}
          max={max}
          step={step}
          value={value}
          aria-label={label}
          onChange={(e) => onChange(Number.parseFloat(e.target.value))}
          className="flex-1 min-w-[80px] h-1.5 cursor-pointer accent-[var(--hud-accent)]"
        />
        <span
          className="hud-tabular w-14 shrink-0 text-right text-[12px]"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {formatValue(value)}
        </span>
      </div>
      {subtitle && (
        <div
          className="text-[11px] leading-[15px]"
          style={{ color: "var(--hud-text-muted)" }}
        >
          {subtitle}
        </div>
      )}
    </div>
  );
}

export function ReorderButtons({
  name,
  index,
  count,
  onMove,
}: {
  name: string;
  index: number;
  count: number;
  onMove: (delta: -1 | 1) => void;
}) {
  return (
    <div className="inline-flex items-center gap-0.5">
      <button
        type="button"
        disabled={index <= 0}
        onClick={() => onMove(-1)}
        aria-label={`Move ${name} up`}
        className="inline-flex h-6 w-6 items-center justify-center rounded-md border-0 bg-transparent transition hover:bg-black/10 dark:hover:bg-white/10 disabled:opacity-30 disabled:cursor-default cursor-pointer"
        style={{ color: "var(--hud-text-muted)" }}
      >
        <ChevronUp className="h-3.5 w-3.5" />
      </button>
      <button
        type="button"
        disabled={index >= count - 1}
        onClick={() => onMove(1)}
        aria-label={`Move ${name} down`}
        className="inline-flex h-6 w-6 items-center justify-center rounded-md border-0 bg-transparent transition hover:bg-black/10 dark:hover:bg-white/10 disabled:opacity-30 disabled:cursor-default cursor-pointer"
        style={{ color: "var(--hud-text-muted)" }}
      >
        <ChevronDown className="h-3.5 w-3.5" />
      </button>
    </div>
  );
}

export function CollapsibleCard({
  title,
  summary,
  defaultOpen = false,
  inline = false,
  children,
}: {
  title: ReactNode;
  summary?: ReactNode;
  defaultOpen?: boolean;
  inline?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const bodyId = useId();
  const wrapperClass = inline ? "" : "hud-settings-card overflow-hidden";

  return (
    <div className={wrapperClass} style={{ borderColor: "var(--hud-border-subtle)" }}>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={() => setOpen((v) => !v)}
        className="flex w-full items-center gap-2 px-3.5 py-2.5 text-left text-[12.5px] font-medium transition hover:bg-black/[0.03] dark:hover:bg-white/[0.03] cursor-pointer"
        style={{ color: "var(--hud-text-secondary)" }}
      >
        <ChevronRight
          className={`h-3.5 w-3.5 shrink-0 transition-transform duration-150 ${
            open ? "rotate-90" : ""
          }`}
          style={{ color: "var(--hud-text-muted)" }}
        />
        <span className="flex-1 truncate">{title}</span>
        {summary != null && (
          <span
            className="hud-tabular text-[11.5px]"
            style={{ color: "var(--hud-text-muted)" }}
          >
            {summary}
          </span>
        )}
      </button>
      {open && (
        <div
          id={bodyId}
          className="border-t divide-y"
          style={{ borderColor: "var(--hud-border-subtle)" }}
        >
          {children}
        </div>
      )}
    </div>
  );
}
