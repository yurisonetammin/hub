import { useEffect, useRef, useState } from "react";
import { agentTools, type FlightEvent } from "../agentToolsApi";
import { useI18n } from "../i18n";
import type { MotionLevel } from "../types";

type Lane = { lane: string; current: FlightEvent; pending: FlightEvent[] };

function point(id: string) {
  if (!id) return null;
  const marker = [...document.querySelectorAll<HTMLElement>("[data-hud-session]")]
    .find((node) => node.dataset.hudSession === id);
  const rect = marker?.getBoundingClientRect();
  if (!rect?.width) return null;
  return {x: rect.left + rect.width / 2, y: rect.top + rect.height / 2, node: marker};
}

export function FlightLayer({motion}: {motion: MotionLevel}) {
  const {t} = useI18n();
  const [lanes, setLanes] = useState<Lane[]>([]);
  const plane = useRef<SVGSVGElement>(null);
  const path = useRef<SVGPathElement>(null);
  const flight = lanes[0]?.current;
  const waiting = lanes[0]?.pending.length ?? 0;

  useEffect(() => {
    const listener = agentTools.onFlight((event) => {
      setLanes((current) => {
        const same = current.find((item) => item.lane === event.lane);
        if (!same) return [...current, {lane: event.lane, current: event, pending: []}];
        return current.map((item) => item.lane === event.lane ? {...item, pending: [...item.pending, event]} : item);
      });
    });
    return () => { void listener.then((off) => off()).catch(() => {}); };
  }, []);

  useEffect(() => {
    if (!flight || !plane.current) return;
    const width = window.innerWidth;
    const height = window.innerHeight;
    const start = point(flight.fromSession) ?? {x: flight.fromLeft ? width * 0.3 : width * 0.7, y: height - 36, node: null};
    const end = point(flight.toSession) ?? {x: flight.fromLeft ? width * 0.7 : width * 0.3, y: Math.min(82, height / 3), node: null};
    const mid = {x: (start.x + end.x) / 2, y: Math.min(start.y, end.y) - 48};
    const route = `M ${start.x} ${start.y} Q ${mid.x} ${mid.y} ${end.x} ${end.y}`;
    path.current?.setAttribute("d", route);
    const reduce = motion === "reduced" || matchMedia("(prefers-reduced-motion: reduce)").matches;
    const place = (point: {x: number; y: number}, angle: number, scale: number) =>
      `translate(${point.x - 14}px, ${point.y - 14}px) rotate(${angle}deg) scale(${scale})`;
    const drop = {x: (start.x + end.x) / 2, y: Math.max(start.y, end.y) + 36};
    const duration = reduce ? 360 : motion === "subtle" ? 700 : 1100;
    const animation = plane.current.animate(reduce ? [
      {opacity: 1, transform: place(end, 0, 1)},
      {opacity: 0, transform: place(end, 0, 1)},
    ] : flight.falls ? [
      {opacity: 0, transform: place(start, 20, 0.75)},
      {opacity: 1, transform: place(mid, -20, 1.05), offset: 0.35},
      {opacity: 0, transform: place(drop, 80, 0.55)},
    ] : [
      {opacity: 0, transform: place(start, 18, 0.75)},
      {opacity: 1, transform: place(start, 0, 1.12), offset: 0.14},
      {opacity: 1, transform: place(mid, -30, 1), offset: 0.55},
      {opacity: 1, transform: place(end, -8, 0.9), offset: 0.86},
      {opacity: 0, transform: place(end, 0, 1.15)},
    ], {duration, easing: "ease-in-out", fill: "both"});
    if (!reduce && end.node && !flight.falls) {
      end.node.animate([{transform: "translateY(0)"}, {transform: "translateY(-4px)"}, {transform: "translateY(0)"}], {duration: 280, delay: 700});
    }
    if (flight.falls && start.node) {
      start.node.animate([
        {transform: "rotate(0deg)"}, {transform: "rotate(-8deg)"}, {transform: "rotate(8deg)"}, {transform: "rotate(0deg)"},
      ], {duration: 420, delay: 500});
    }
    let live = true;
    const advance = () => {
      if (!live) return;
      live = false;
      setLanes((current) => current.flatMap((item) => {
        if (item.lane !== flight.lane) return [item];
        const [next, ...pending] = item.pending;
        return next ? [{lane: item.lane, current: next, pending}] : [];
      }));
    };
    animation.onfinish = advance;
    const timer = window.setTimeout(advance, duration + 400);
    return () => { live = false; window.clearTimeout(timer); animation.cancel(); };
  }, [flight, motion]);

  if (!flight) return null;
  return (
    <div className="pointer-events-none fixed inset-0 z-50 overflow-hidden">
      <div role="status" className="sr-only">{flight.falls ? t("tools.flight_fell") : flight.arrives ? t("tools.flight_arrived") : t("tools.flight_sent")}</div>
      <svg className="absolute inset-0 h-full w-full" aria-hidden>
        <path ref={path} fill="none" stroke="rgb(125 211 252 / 0.85)" strokeDasharray="5 6" strokeWidth="1.5" />
      </svg>
      <svg ref={plane} aria-hidden className="absolute left-0 top-0 h-7 w-7 opacity-0" viewBox="0 0 32 32">
        <path d="M3 16 L29 4 L18 28 L14 18 Z" fill="#e0f2fe" stroke="#0369a1" strokeWidth="1.2" />
        <path d="M14 18 L29 4" stroke="#0369a1" strokeWidth="1" />
        {waiting > 0 && <text x="22" y="8" fontSize="9" fontWeight="700" fill="#082f49">+{waiting}</text>}
      </svg>
    </div>
  );
}
