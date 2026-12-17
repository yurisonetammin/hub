import { Check, Image, ImageOff, Palette } from "lucide-react";
import { useId, useState } from "react";
import { useI18n } from "../../../i18n";

const styles = ["prism", "song", "neon"] as const;
type Style = typeof styles[number];
const key = "agent-hud-workbench-theme-v1";

interface Preference { style: Style; artwork: boolean }

function loadPreference(): Preference {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "null");
    if (styles.includes(value?.style)) return { style: value.style, artwork: value.artwork !== false };
  } catch { /* Storage may have been cleared or disabled. */ }
  return { style: "prism", artwork: true };
}

export function useWorkbenchTheme() {
  const [value, setValue] = useState(loadPreference);
  function update(patch: Partial<Preference>) {
    const next = { ...value, ...patch };
    setValue(next);
    try { localStorage.setItem(key, JSON.stringify(next)); } catch { /* Keep the session preference. */ }
  }
  return { ...value, update };
}

export function ThemePicker({ theme }: { theme: ReturnType<typeof useWorkbenchTheme> }) {
  const { t } = useI18n();
  const id = useId();
  const label = t("workspace.theme_title");
  const toggle = t(theme.artwork ? "workspace.art_hide" : "workspace.art_show");
  return <>
    <button type="button" className="wb-rail-btn" title={toggle} aria-label={toggle}
      onClick={() => theme.update({ artwork: !theme.artwork })}>
      {theme.artwork ? <ImageOff size={16} /> : <Image size={16} />}
    </button>
    <button type="button" className="wb-rail-btn" title={label} aria-label={label} popoverTarget={id}>
      <Palette size={17} />
    </button>
    <div className="wb-theme-picker" id={id} popover="auto" role="group" aria-label={label}>
      <strong>{label}</strong>
      {styles.map(style =>
        <button type="button" key={style} data-preview={style} aria-pressed={theme.style === style}
          onClick={() => theme.update({ style })}>
          <span aria-hidden="true" />{t(`workspace.theme_${style}`)}
          {theme.style === style && <Check size={16} />}
        </button>)}
    </div>
  </>;
}
