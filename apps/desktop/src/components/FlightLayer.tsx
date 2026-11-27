import { useEffect, useRef, useState } from "react";
import { Send } from "lucide-react";
import { agentTools, type MessageReceipt } from "../agentToolsApi";
import { useI18n } from "../i18n";
import type { MotionLevel } from "../types";

const accepted = new Set(["queued", "started", "steered"]);

function endpoint(id: string | null) {
  if (!id) return null;
  const marker = [...document.querySelectorAll<HTMLElement>("[data-hud-session]")]
    .find((node) => node.dataset.hudSession === id);
  const rect = marker?.getBoundingClientRect();
  if (!rect?.width) return null;
  return {x: rect.left + rect.width / 2, y: rect.top + rect.height / 2};
}

export function FlightLayer({motion}: {motion: MotionLevel}) {
  const {t} = useI18n();
  const [flights, setFlights] = useState<MessageReceipt[]>([]);
  const plane = useRef<HTMLDivElement>(null);
  const seen = useRef<string[]>([]);
  const flight = flights[0];

  useEffect(() => {
    const listener = agentTools.onFlight((event) => {
      if (!accepted.has(event.state) || seen.current.includes(event.id)) return;
      seen.current = [...seen.current.slice(-39), event.id];
      setFlights((events) => [...events.slice(0, 5), event]);
    });
    return () => { void listener.then((off) => off()).catch(() => {}); };
  }, []);

  useEffect(() => {
    if (!flight || !plane.current) return;
    const width = window.innerWidth;
    const height = window.innerHeight;
    const start = endpoint(flight.from) ?? {x: width / 2, y: height - 27};
    const end = endpoint(flight.to) ?? {x: width / 2, y: Math.min(82, height / 3)};
    const bend = width < 100 ? 12 : Math.min(72, width / 5);
    const middle = {x: Math.min(width - 14, (start.x + end.x) / 2 + bend), y: (start.y + end.y) / 2};
    const transform = (point: {x: number; y: number}, angle: number, scale: number) =>
      `translate(${point.x - 12}px,${point.y - 12}px) rotate(${angle}deg) scale(${scale})`;
    const reduce = motion === "reduced" || matchMedia("(prefers-reduced-motion: reduce)").matches;
    const animation = plane.current.animate(reduce ? [
      {opacity: 1, transform: transform(end, 0, 1)},
      {opacity: 0, transform: transform(end, 0, 1)},
    ] : [
      {opacity: 0, transform: transform(start, 25, 0.75)},
      {opacity: 1, transform: transform(start, 0, 1), offset: 0.16},
      {opacity: 1, transform: transform(middle, -70, 1.15), offset: 0.56},
      {opacity: 1, transform: transform(end, -105, 0.8), offset: 0.86},
      {opacity: 0, transform: transform(end, -105, 0.55)},
    ], {duration: reduce ? 360 : motion === "subtle" ? 640 : 1060, easing: "ease-in-out", fill: "both"});
    animation.onfinish = () => setFlights((events) => events.filter(({id}) => id !== flight.id));
    return () => animation.cancel();
  }, [flight, motion]);

  if (!flight) return null;
  return (
    <div className="pointer-events-none fixed inset-0 z-50 overflow-hidden">
      <div role="status" className="sr-only">{t(`tools.receipt_${flight.state}`)}</div>
      <div ref={plane} aria-hidden className="absolute left-0 top-0 flex h-6 w-6 items-center justify-center rounded-full border border-sky-200/80 bg-sky-400 text-slate-950 opacity-0 shadow-md shadow-sky-400/50">
        <Send className="h-3.5 w-3.5" strokeWidth={2.5} />
      </div>
    </div>
  );
}
