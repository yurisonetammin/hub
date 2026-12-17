import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

type Fields = Record<string, unknown>;

export const workbenchAction = <T,>(action: Fields) => invoke<T>("workspace_action", { action });

export const stageAction = <T,>(stage: "managed" | "media", kind: string, fields: Fields = {}) =>
  invoke<T>("workspace_action", { action: { kind: stage, action: { kind, ...fields } } });

const liveDrafts = new Map<string, () => string>();
const draftStamps = new Map<string, number>();
const carets = new Map<string, { start: number; end: number; composing: boolean }>();
const queuedInserts = new Map<string, string>();

export function rememberCaret(key: string, start: number, end: number) {
  const previous = carets.get(key);
  carets.set(key, { start, end, composing: previous?.composing ?? false });
}

export function setComposing(key: string, composing: boolean) {
  const previous = carets.get(key) ?? { start: 0, end: 0, composing: false };
  carets.set(key, { ...previous, composing });
  if (composing) return;
  const queued = queuedInserts.get(key);
  queuedInserts.delete(key);
  if (queued) applyInsert(key, queued);
}

function applyInsert(key: string, text: string) {
  const current = currentText(key);
  if (current.split(/\s+/).includes(text)) return;
  const caret = carets.get(key);
  const start = Math.min(caret?.start ?? current.length, current.length);
  const end = Math.min(Math.max(caret?.end ?? start, start), current.length);
  const prefix = current.slice(0, start);
  const gap = prefix.length > 0 && !/\s$/.test(prefix) ? " " : "";
  const next = `${prefix}${gap}${text}${current.slice(end)}`;
  touchDraft(key);
  localStorage.setItem(key, next);
  window.dispatchEvent(new CustomEvent("agent-hud-draft", { detail: { key, text: next } }));
}

export function touchDraft(key: string) {
  const next = (draftStamps.get(key) ?? 0) + 1;
  draftStamps.set(key, next);
  return next;
}

export function draftStamp(key: string) {
  return draftStamps.get(key) ?? 0;
}

function currentText(key: string) {
  return liveDrafts.get(key)?.() ?? localStorage.getItem(key) ?? "";
}

export function useDraft(storageKey: string) {
  const [draft, setDraft] = useState("");
  const draftRef = useRef(draft);
  draftRef.current = draft;
  useEffect(() => {
    draftRef.current = localStorage.getItem(storageKey) ?? "";
    setDraft(draftRef.current);
    liveDrafts.set(storageKey, () => draftRef.current);
    const onInsert = (event: Event) => {
      const detail = (event as CustomEvent<{ key?: string; text?: string }>).detail;
      if (detail?.key === storageKey && typeof detail.text === "string") {
        draftRef.current = detail.text;
        touchDraft(storageKey);
        setDraft(detail.text);
      }
    };
    window.addEventListener("agent-hud-draft", onInsert);
    return () => {
      liveDrafts.delete(storageKey);
      localStorage.setItem(storageKey, draftRef.current);
      window.removeEventListener("agent-hud-draft", onInsert);
    };
  }, [storageKey]);
  return [draft, setDraft] as const;
}

export function insertDraft(room: string, chat: string, token: string) {
  const key = chat ? `agent-hud-workspace-draft:chat:${chat}` : `agent-hud-workspace-draft:${room}`;
  const text = token.startsWith("@") ? token : `@${token}`;
  if (carets.get(key)?.composing) { queuedInserts.set(key, text); return; }
  applyInsert(key, text);
}

export function stashDraft(storageKey: string, text?: string, image?: string) {
  if (text?.trim()) {
    const current = currentText(storageKey);
    const next = current.trim() ? `${current}\n${text.trim()}` : text.trim();
    localStorage.setItem(storageKey, next);
    window.dispatchEvent(new CustomEvent("agent-hud-draft", { detail: { key: storageKey, text: next } }));
  }
  if (image) {
    const saved = readList(`${storageKey}:images`);
    const url = image.startsWith("data:") ? image : `data:image/png;base64,${image}`;
    const next = [...saved, url].slice(-4);
    localStorage.setItem(`${storageKey}:images`, JSON.stringify(next));
    notifyImages(storageKey);
  }
}

// Keep user-picked files in this window only. A late FileReader result belongs to its original chat.
const uploads = new Map<string, string[]>();
const notifyImages = (key: string) => window.dispatchEvent(new CustomEvent("agent-hud-images", { detail: key }));

function draftImages(key: string) {
  return [...readList(`${key}:images`), ...(uploads.get(key) ?? [])].slice(0, 4);
}

export function useDraftImages(key: string) {
  const [state, setState] = useState(() => ({ key, images: draftImages(key) }));
  useEffect(() => {
    const refresh = () => setState({ key, images: draftImages(key) });
    const changed = (event: Event) => { if ((event as CustomEvent<string>).detail === key) refresh(); };
    refresh();
    window.addEventListener("agent-hud-images", changed);
    return () => window.removeEventListener("agent-hud-images", changed);
  }, [key]);
  return state.key === key ? state.images : [];
}

export function attachDraftFiles(key: string, files: File[]) {
  const pending = uploads.get(key) ?? [];
  uploads.set(key, pending);
  for (const file of files.slice(0, 4 - draftImages(key).length)) {
    const reader = new FileReader();
    reader.onload = () => {
      if (uploads.get(key) !== pending || typeof reader.result !== "string" || draftImages(key).length >= 4) return;
      pending.push(reader.result);
      notifyImages(key);
    };
    reader.readAsDataURL(file);
  }
}

export function removeDraftImage(key: string, url: string) {
  const saved = readList(`${key}:images`).filter((item) => item !== url);
  localStorage.setItem(`${key}:images`, JSON.stringify(saved));
  const pending = uploads.get(key);
  if (pending) {
    const next = pending.filter((item) => item !== url);
    uploads.set(key, next);
  }
  touchDraft(key);
  notifyImages(key);
}

export function clearStashedImages(key: string) {
  uploads.delete(key);
  localStorage.removeItem(`${key}:images`);
  notifyImages(key);
}

function readList(key: string) {
  try {
    const parsed = JSON.parse(localStorage.getItem(key) ?? "[]") as unknown;
    return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string") : [];
  } catch {
    return [];
  }
}
