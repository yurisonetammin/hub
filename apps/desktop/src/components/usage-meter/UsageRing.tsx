import { useEffect, useRef, useState, type CSSProperties } from "react";
import {
  USAGE_DURATION_S,
  USAGE_EASE,
  arcPath,
  isWholeRing,
  itemShare,
  markTrack,
  simpleRingSpec,
  usageArcs,
  type RingItem,
  type RingSpec,
  type RingStyle,
  type UsageArc,
} from "./arcs";

export type { RingItem };

interface DrawnArc extends UsageArc {
  percent: number;
  opacity: number;
  color: string;
}

/** Concentric rings (`rings`) or segmented ring (`segments`) with smooth SVG interpolation. */
export function UsageRing({
  style,
  items,
  spec,
  track,
  highlight,
  reduceMotion = false,
  className,
  styles,
}: {
  style: RingStyle;
  items: RingItem[];
  spec: RingSpec;
  track: string;
  highlight?: number | null;
  reduceMotion?: boolean;
  className?: string;
  styles?: CSSProperties;
}) {
  const target = usageArcs(style, items.length, spec).map(
    (arc, i): DrawnArc => ({
      ...arc,
      percent: itemShare(items[i].percent),
      opacity: 1,
      color: items[i].color,
    }),
  );
  const frame = useTween(target, reduceMotion);
  const center = spec.size / 2;

  return (
    <svg
      viewBox={`0 0 ${spec.size} ${spec.size}`}
      width={spec.size}
      height={spec.size}
      aria-hidden="true"
      className={className}
      style={{ overflow: "visible", display: "block", ...styles }}
    >
      {frame.map((arc, i) => {
        if (arc.opacity <= 0.01) return null;
        const whole = isWholeRing(arc);
        const fillEnd = arc.start + ((arc.end - arc.start) * arc.percent) / 100;
        return (
          <g
            key={i}
            style={{
              opacity: highlight == null || highlight === i ? 1 : 0.28,
              transition: reduceMotion ? undefined : "opacity 0.18s ease",
            }}
          >
            <g opacity={arc.opacity}>
              <path
                d={arcPath(center, arc, arc.start, arc.end)}
                fill="none"
                stroke={track}
                strokeWidth={arc.width}
                strokeLinecap={whole ? "butt" : "round"}
              />
              {arc.percent > 0.3 && (
                <path
                  d={arcPath(center, arc, arc.start, fillEnd)}
                  fill="none"
                  stroke={arc.color}
                  strokeWidth={arc.width}
                  strokeLinecap="round"
                />
              )}
            </g>
          </g>
        );
      })}
    </svg>
  );
}

/** Convenience wrapper placing a `UsageRing` directly around a Simple mark logo. */
export function MarkRing({
  style,
  items,
  size,
  ringWidth,
  light,
  reduceMotion = false,
  styles = { position: "absolute", inset: 0 },
}: {
  style: RingStyle;
  items: RingItem[];
  size: number;
  ringWidth: number;
  light: boolean;
  reduceMotion?: boolean;
  styles?: CSSProperties;
}) {
  const track = markTrack(light);
  return (
    <UsageRing
      style={style}
      items={items.length > 0 ? items : [{ percent: null, color: track }]}
      spec={simpleRingSpec(size, ringWidth)}
      track={track}
      reduceMotion={reduceMotion}
      styles={styles}
    />
  );
}

function useTween(target: DrawnArc[], reduceMotion: boolean): DrawnArc[] {
  const [frame, setFrame] = useState(target);
  const shown = useRef(target);
  const key = JSON.stringify(target);

  useEffect(() => {
    const from = shown.current;
    if (reduceMotion || JSON.stringify(from) === key) {
      shown.current = target;
      setFrame(target);
      return;
    }
    const pairs = Array.from(
      { length: Math.max(from.length, target.length) },
      (_, i) => {
        const a = from[i];
        const b = target[i];
        if (a && b) return { a, b, gone: false };
        if (b) {
          return {
            a: { ...b, end: b.start, percent: 0, opacity: 0 },
            b,
            gone: false,
          };
        }
        return {
          a,
          b: { ...a, end: a.start, percent: 0, opacity: 0 },
          gone: true,
        };
      },
    );
    const began = performance.now();
    const duration = USAGE_DURATION_S * 1000;
    let raf = 0;
    const step = (now: number) => {
      const t = Math.min(1, (now - began) / duration);
      const e = cubicEase(t);
      const drawn = pairs.map(({ a, b }) => ({
        radius: mix(a.radius, b.radius, e),
        width: mix(a.width, b.width, e),
        start: mix(a.start, b.start, e),
        end: mix(a.end, b.end, e),
        percent: mix(a.percent, b.percent, e),
        opacity: mix(a.opacity, b.opacity, e),
        color: b.color,
      }));
      shown.current = drawn.filter((_, i) => !pairs[i].gone || t < 1);
      setFrame(t < 1 ? drawn : target);
      if (t < 1) raf = requestAnimationFrame(step);
      else shown.current = target;
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
    // `key` serializes `target` so the effect only restarts on actual geometry changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, reduceMotion]);

  return frame;
}

const mix = (a: number, b: number, t: number) => a + (b - a) * t;

function cubicEase(t: number): number {
  const [x1, y1, x2, y2] = USAGE_EASE;
  const bez = (p1: number, p2: number, s: number) =>
    3 * (1 - s) * (1 - s) * s * p1 + 3 * (1 - s) * s * s * p2 + s * s * s;
  let lo = 0;
  let hi = 1;
  let s = t;
  for (let i = 0; i < 18; i++) {
    s = (lo + hi) / 2;
    if (bez(x1, x2, s) < t) lo = s;
    else hi = s;
  }
  return bez(y1, y2, s);
}
