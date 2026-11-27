import { createContext, useContext, useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { agentTools, type HudDesign, type HudLayout } from "../agentToolsApi";
import { useI18n } from "../i18n";

const EMPTY_LAYOUT: HudLayout = {
  accent: null, surfaceOpacity: null, compact: false, tabOrder: [], hiddenWidgets: [], caption: null,
};
const LayoutContext = createContext<HudLayout>(EMPTY_LAYOUT);
const DesignContext = createContext<HudDesign | null>(null);
const RedactionContext = createContext(false);

export function useHudLayout() {
  return useContext(LayoutContext);
}

export function useHudRedaction() {
  return useContext(RedactionContext);
}

export function useHudDesign() {
  const [design, setDesign] = useState<HudDesign | null>(null);
  useEffect(() => {
    let active = true;
    let version = 0;
    const refresh = () => {
      const current = ++version;
      void agentTools.design().then((design) => {
        if (active && version === current) setDesign(design);
      }).catch(() => {});
    };
    const listener = agentTools.onDesign(refresh);
    refresh();
    void listener.then(refresh).catch(() => {});
    return () => {
      active = false;
      void listener.then((off) => off()).catch(() => {});
    };
  }, []);
  return design;
}

export function HudDesignFrame({design, redact, children}: {
  design: HudDesign | null;
  redact: boolean;
  children: ReactNode;
}) {
  const layout = design?.layout ?? EMPTY_LAYOUT;
  const style = layout.accent ? {"--hud-custom-accent": layout.accent} as CSSProperties : undefined;
  return (
    <DesignContext.Provider value={redact ? null : design}>
      <RedactionContext.Provider value={redact}>
        <LayoutContext.Provider value={redact && layout.caption ? {...layout, caption: "••••••"} : layout}>
          <div
            className="relative h-full w-full"
            style={style}
            data-hud-compact={layout.compact || undefined}
            data-hidden-widgets={layout.hiddenWidgets.join(" ")}
            inert={redact || undefined}
          >
            {children}
          </div>
        </LayoutContext.Provider>
      </RedactionContext.Provider>
    </DesignContext.Provider>
  );
}

export function DesignReview() {
  const {t} = useI18n();
  const design = useContext(DesignContext);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!design?.draft) return null;
  const commit = async (save: boolean) => {
    setWorking(true);
    setError(null);
    try {
      await agentTools.resolveDesign(design.revision, save);
    } catch (err) {
      setError(String(err));
    } finally {
      setWorking(false);
    }
  };
  return (
    <div className="mx-3 mt-2 rounded-lg border border-sky-400/35 bg-sky-950 p-2 text-[11px] text-sky-100">
      <div className="flex items-center justify-between gap-2">
        <span>{t("tools.design_draft")}</span>
        <div className="flex shrink-0 gap-1">
          <button disabled={working} onClick={() => void commit(false)} className="rounded px-2 py-1 hover:bg-sky-900">
            {t("tools.discard")}
          </button>
          <button disabled={working} onClick={() => void commit(true)} className="rounded bg-sky-300 px-2 py-1 font-semibold text-slate-950">
            {t("tools.save")}
          </button>
        </div>
      </div>
      {error && <p role="alert" className="mt-1 break-words text-rose-200">{error}</p>}
    </div>
  );
}
