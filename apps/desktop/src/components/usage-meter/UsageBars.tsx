import {
  USAGE_DURATION_S,
  USAGE_EASE,
  itemShare,
  markTrack,
  type RingItem,
} from "./arcs";

/** Stacked mini horizontal progress bars drawn beside an agent logo (`bars` style). */
export function UsageBars({
  items,
  length,
  height,
  thickness,
  gap,
  track,
  reduceMotion = false,
}: {
  items: RingItem[];
  length: number;
  height: number;
  thickness: number;
  gap: number;
  track: string;
  reduceMotion?: boolean;
}) {
  const [x1, y1, x2, y2] = USAGE_EASE;
  const shown = items.length > 0 ? items : [{ percent: null, color: track }];

  return (
    <span
      aria-hidden="true"
      style={{
        display: "flex",
        flexDirection: "column",
        justifyContent: "center",
        gap,
        width: length,
        height,
        flexShrink: 0,
      }}
    >
      {shown.map((item, i) => (
        <span
          key={i}
          style={{
            display: "block",
            height: thickness,
            borderRadius: thickness / 2,
            background: track,
            overflow: "hidden",
          }}
        >
          <span
            style={{
              display: "block",
              height: "100%",
              width: `${itemShare(item.percent)}%`,
              borderRadius: "inherit",
              background: item.color,
              transition: reduceMotion
                ? undefined
                : `width ${USAGE_DURATION_S}s cubic-bezier(${x1}, ${y1}, ${x2}, ${y2})`,
            }}
          />
        </span>
      ))}
    </span>
  );
}

/** Proportioned mini bars for a Simple HUD mark of diameter `size`. */
export function MarkBars({
  items,
  size,
  ringWidth,
  light,
  reduceMotion = false,
}: {
  items: RingItem[];
  size: number;
  ringWidth: number;
  light: boolean;
  reduceMotion?: boolean;
}) {
  const clamped = Math.max(16, Math.min(60, size));
  const length = Math.round(clamped * 1.05);
  const thickness = Math.max(2, Math.min(5, ringWidth + 0.5));
  const gap = Math.max(1.5, clamped * 0.08);
  return (
    <UsageBars
      items={items}
      length={length}
      height={clamped}
      thickness={thickness}
      gap={gap}
      track={markTrack(light)}
      reduceMotion={reduceMotion}
    />
  );
}
