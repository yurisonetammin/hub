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
    const onInsert = (event: Event) => {
      const detail = (event as CustomEvent<{ key?: string; text?: string }>).detail;
      if (detail?.key === storageKey && typeof detail.text === "string") setDraft(detail.text);
    };
    window.addEventListener("agent-hud-draft", onInsert);
    return () => {
      localStorage.setItem(storageKey, draftRef.current);
      window.removeEventListener("agent-hud-draft", onInsert);
    };
  }, [storageKey]);
  return [draft, setDraft] as const;
}

export function insertDraft(room: string, chat: string, token: string) {
  const key = chat ? `agent-hud-workspace-draft:chat:${chat}` : `agent-hud-workspace-draft:${room}`;
  const text = token.startsWith("@") ? token : `@${token}`;
  const current = localStorage.getItem(key) ?? "";
  const next = current.includes(text) ? current : `${current}${current.trim() ? " " : ""}${text}`;
  localStorage.setItem(key, next);
  window.dispatchEvent(new CustomEvent("agent-hud-draft", { detail: { key, text: next } }));
}

export function useInspectorDraft(setDraft: (value: string | ((current: string) => string)) => void) {
  useEffect(() => {
    const events = listen<{ text?: string; image?: string }>("workspace://inspector-draft", event => {
      const text = event.payload.text?.trim();
      if (text) setDraft(current => current ? `${current}\n${text}` : text);
      if (event.payload.image) window.dispatchEvent(new CustomEvent("agent-hud-image", { detail: event.payload.image }));
    });
    return () => { void events.then(off => off()).catch(() => {}); };
  }, [setDraft]);
}
