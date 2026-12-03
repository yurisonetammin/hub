import { useEffect, useRef, useState } from "react";
import { smoothPath } from "./statsHelpers";

function useMeasuredWidth() {
  const ref = useRef<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const update = () => setWidth(el.clientWidth);
    update();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  return { ref, width };
}

/** Smooth SVG area + line sparkline with end-dot for the 5 top KPI cards. */
export function TrendSparkline({
  values,
  light,
  height = 28,
}: {
  values: (number | null)[];
  light: boolean;
  height?: number;
}) {
  const { ref, width } = useMeasuredWidth();
  const known = values.filter((v): v is number => v != null && Number.isFinite(v));
  const low = Math.min(0, ...known);
  const high = Math.max(0, ...known);
  const span = high - low || 1;
  const padX = 3;
  const padY = 3;
  const usableW = Math.max(1, width - padX * 2);
  const step = values.length > 1 ? usableW / (values.length - 1) : 0;

  const points: [number, number][] = [];
  values.forEach((v, idx) => {
    if (v == null || !Number.isFinite(v)) return;
    const x = padX + idx * step;
    const y = padY + (1 - (v - low) / span) * (height - padY * 2);
    points.push([x, y]);
  });

  const lineColor = light ? "rgba(0,0,0,0.42)" : "rgba(255,255,255,0.52)";
  const last = points[points.length - 1];
  const d = points.length > 1 ? smoothPath(points) : "";

  return (
    <div ref={ref} style={{ height, minWidth: 0 }} aria-hidden="true">
      {width > 0 && points.length > 1 && last && (
        <svg width={width} height={height} className="block overflow-visible">
          <path
            d={`${d} L${last[0].toFixed(2)},${height} L${points[0][0].toFixed(2)},${height} Z`}
            fill={lineColor}
            opacity={0.12}
          />
          <path
            d={d}
            fill="none"
            stroke={lineColor}
            strokeWidth={1.5}
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <circle cx={last[0]} cy={last[1]} r={2.5} fill={lineColor} />
        </svg>
      )}
      {width > 0 && points.length === 1 && (
        <svg width={width} height={height} className="block">
          <line
            x1={padX}
            y1={height - padY}
            x2={width - padX}
            y2={height - padY}
            stroke={lineColor}
            strokeWidth={1}
            opacity={0.35}
          />
          <circle cx={width - padX} cy={points[0][1]} r={2.5} fill={lineColor} />
        </svg>
      )}
    </div>
  );
}

/** Compact vertical bar sparkline for per-agent detail cards. */
export function MiniBarSparkline({
  values,
  color,
  height = 28,
}: {
  values: number[];
  color: string;
  height?: number;
}) {
  const { ref, width } = useMeasuredWidth();
  const peak = Math.max(0, ...values);
  const count = values.length;

  return (
    <div ref={ref} style={{ height, minWidth: 0 }} aria-hidden="true">
      {width > 0 && count > 0 && (
        <svg width={width} height={height} className="block">
          {values.map((v, idx) => {
            const ratio = peak > 0 ? Math.max(0, v / peak) : 0;
            if (ratio <= 0.001) return null;
            const slot = width / count;
            const barW = Math.max(1.5, slot * 0.62);
            const x = idx * slot + (slot - barW) / 2;
            const barH = Math.max(2, height * ratio);
            return (
              <rect
                key={idx}
                x={x}
                y={height - barH}
                width={barW}
                height={barH}
                rx={1}
                fill={color}
                opacity={0.85}
              />
            );
          })}
        </svg>
      )}
    </div>
  );
}
