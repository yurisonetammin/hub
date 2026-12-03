export type Rgba255 = readonly [number, number, number, number];
export type LinearRgba = readonly [number, number, number, number];

const cssColorCache = new Map<string, Rgba255>();
let probeCtx: CanvasRenderingContext2D | null = null;

function clampByte(n: number): number {
  return Math.max(0, Math.min(255, Math.round(n)));
}

function parseHex(hex: string): Rgba255 | null {
  const raw = hex.slice(1).trim();
  if (raw.length === 3 || raw.length === 4) {
    const r = parseInt(raw[0] + raw[0], 16);
    const g = parseInt(raw[1] + raw[1], 16);
    const b = parseInt(raw[2] + raw[2], 16);
    const a = raw.length === 4 ? parseInt(raw[3] + raw[3], 16) : 255;
    if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b) || Number.isNaN(a)) {
      return null;
    }
    return [r, g, b, a];
  }
  if (raw.length === 6 || raw.length === 8) {
    const r = parseInt(raw.slice(0, 2), 16);
    const g = parseInt(raw.slice(2, 4), 16);
    const b = parseInt(raw.slice(4, 6), 16);
    const a = raw.length === 8 ? parseInt(raw.slice(6, 8), 16) : 255;
    if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b) || Number.isNaN(a)) {
      return null;
    }
    return [r, g, b, a];
  }
  return null;
}

function parseRgbFunc(input: string): Rgba255 | null {
  const match = input.match(
    /^rgba?\(\s*([\d.]+)\s*[,\s]\s*([\d.]+)\s*[,\s]\s*([\d.]+)(?:\s*[,/]\s*([\d.]+%?))?\s*\)$/i,
  );
  if (!match) return null;
  const r = clampByte(Number(match[1]));
  const g = clampByte(Number(match[2]));
  const b = clampByte(Number(match[3]));
  let a = 255;
  if (match[4] !== undefined) {
    const rawA = match[4].endsWith("%")
      ? Number(match[4].slice(0, -1)) / 100
      : Number(match[4]);
    a = clampByte(rawA * 255);
  }
  return [r, g, b, a];
}

function parseViaCanvas(css: string): Rgba255 {
  if (typeof document === "undefined") return [56, 189, 248, 255];
  if (!probeCtx) {
    const probe = document.createElement("canvas");
    probe.width = 1;
    probe.height = 1;
    probeCtx = probe.getContext("2d", { willReadFrequently: true });
  }
  if (!probeCtx) return [56, 189, 248, 255];
  probeCtx.clearRect(0, 0, 1, 1);
  probeCtx.fillStyle = "#38bdf8";
  probeCtx.fillStyle = css;
  probeCtx.fillRect(0, 0, 1, 1);
  const d = probeCtx.getImageData(0, 0, 1, 1).data;
  return [d[0], d[1], d[2], d[3]];
}

/** Parses any CSS color string into 0..255 sRGB RGBA channels with memoization. */
export function parseCssColor(css: string): Rgba255 {
  const key = css.trim();
  const cached = cssColorCache.get(key);
  if (cached) return cached;
  let parsed: Rgba255 | null = null;
  if (key.startsWith("#")) parsed = parseHex(key);
  else if (key.startsWith("rgb")) parsed = parseRgbFunc(key);
  const result = parsed ?? parseViaCanvas(key);
  if (cssColorCache.size > 256) cssColorCache.clear();
  cssColorCache.set(key, result);
  return result;
}

function srgbToLinearChannel(channel255: number): number {
  const c = channel255 / 255;
  return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
}

/** Decodes a CSS color string to linear sRGB floats (0..1) for WGSL uniforms. */
export function toLinearRgba(css: string): LinearRgba {
  const [r, g, b, a] = parseCssColor(css);
  return [
    srgbToLinearChannel(r),
    srgbToLinearChannel(g),
    srgbToLinearChannel(b),
    a / 255,
  ];
}

/** Normalizes primary/secondary/multi-stop colors into 4 shader stops + active stop count. */
export function resolveGradientStops(
  color: string,
  secondaryColor?: string,
  colors?: readonly string[],
): { stops: [string, string, string, string]; stopCount: number } {
  const list =
    colors && colors.length > 0
      ? colors.slice(0, 4)
      : secondaryColor
        ? [color, secondaryColor]
        : [color];
  const fallback = list[0] || "#38bdf8";
  const last = list[list.length - 1] || fallback;
  return {
    stops: [
      list[0] ?? fallback,
      list[1] ?? last,
      list[2] ?? last,
      list[3] ?? last,
    ],
    stopCount: Math.max(1, Math.min(4, list.length)),
  };
}
