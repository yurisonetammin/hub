import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";

type Fields = Record<string, unknown>;

export const workbenchAction = <T,>(action: Fields) => invoke<T>("workspace_action", { action });

export const stageAction = <T,>(stage: "managed" | "media", kind: string, fields: Fields = {}) =>
  invoke<T>("workspace_action", { action: { kind: stage, action: { kind, ...fields } } });

export function useDraft(storageKey: string) {
  const [draft, setDraft] = useState("");
  const draftRef = useRef(draft);
  draftRef.current = draft;
  useEffect(() => {
    setDraft(localStorage.getItem(storageKey) ?? "");
    return () => localStorage.setItem(storageKey, draftRef.current);
  }, [storageKey]);
  return [draft, setDraft] as const;
}

export function useInspectorDraft(setDraft: (value: string | ((current: string) => string)) => void) {
  useEffect(() => {
    const events = listen<{ text?: string }>("workspace://inspector-draft", event => {
      const text = event.payload.text?.trim();
      if (text) setDraft(current => current ? `${current}\n${text}` : text);
    });
    return () => { void events.then(off => off()).catch(() => {}); };
  }, [setDraft]);
}
