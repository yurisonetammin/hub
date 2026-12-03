import { toLinearRgba } from "./colorUtils";
import { computeEdgeBleed } from "./glowFrameRate";
import {
  EDGE_INDEX,
  EFFECT_INDEX,
  ORIGIN_INDEX,
  STYLE_INDEX,
  type GlowFrameParams,
} from "./types";

/** Total float32 elements in RimUniforms (48 floats = 192 bytes, 16-byte aligned). */
export const RIM_UNIFORM_FLOATS = 48;

/**
 * Packs GlowFrameParams + canvas dimensions into a 48-float uniform buffer matching RimUniforms.
 */
export function packRimUniforms(
  out: Float32Array,
  params: GlowFrameParams,
  pixelWidth: number,
  pixelHeight: number,
  cssWidth: number,
  cssHeight: number,
): void {
  out.set(toLinearRgba(params.colors[0]), 0);
  out.set(toLinearRgba(params.colors[1]), 4);
  out.set(toLinearRgba(params.colors[2]), 8);
  out.set(toLinearRgba(params.colors[3]), 12);
  out.set(toLinearRgba(params.pulseColor), 16);

  const bleed = computeEdgeBleed(params.edge, params.padding);
  const stripW = Math.max(4, cssWidth - bleed.bleedLeft - bleed.bleedRight);
  const stripH = Math.max(4, cssHeight - bleed.bleedTop - bleed.bleedBottom);
  const pad = Math.max(4, params.padding);
  const pitch = Math.max(3, params.pitch);
  const fadeRows = Math.max(1.2, (pad / pitch) * 0.78);
  const coreRows = Math.max(0.25, (pad / pitch) * 0.16);

  out[20] = Math.max(1, pixelWidth);
  out[21] = Math.max(1, pixelHeight);
  out[22] = Math.max(1, cssWidth);
  out[23] = Math.max(1, cssHeight);
  out[24] = bleed.bleedLeft;
  out[25] = bleed.bleedTop;
  out[26] = stripW;
  out[27] = stripH;

  out[28] = Math.max(0, params.radius);
  out[29] = params.edge === "notch" ? Math.min(12, stripH * 0.35) : 0;
  out[30] = EDGE_INDEX[params.edge];
  out[31] = STYLE_INDEX[params.style];
  out[32] = EFFECT_INDEX[params.effect];
  out[33] = Math.max(0.5, params.periodSeconds);
  out[34] = 0.52; // breath depth
  out[35] = Math.max(0, Math.min(1, params.intensity));
  out[36] = pad * 0.58; // blur reach
  out[37] = pad * 0.34; // blur feather
  out[38] = pitch;
  out[39] = coreRows;
  out[40] = fadeRows;
  out[41] = 0.92; // cellDensity
  out[42] = params.clock;
  out[43] = Math.max(1, Math.min(4, params.stopCount));
  out[44] = params.pulseProgress;
  out[45] = ORIGIN_INDEX[params.pulseOrigin];
  out[46] = params.animating ? 1.0 : 0.0;
  out[47] = 0.0;
}

/** Complete WGSL vertex + fragment shader supporting 6 styles, 6 effects, 6 edge modes & directional pulse. */
export const RIM_WGSL_SHADER = /* wgsl */ `
struct RimUniforms {
  colorA: vec4f,
  colorB: vec4f,
  colorC: vec4f,
  colorD: vec4f,
  pulseColor: vec4f,
  resolution: vec2f,
  boxSize: vec2f,
  stripOrigin: vec2f,
  stripSize: vec2f,
  corner: f32,
  shoulder: f32,
  edgeMode: f32,
  pattern: f32,
  motionKind: f32,
  cycle: f32,
  depth: f32,
  strength: f32,
  reach: f32,
  feather: f32,
  cellPitch: f32,
  coreRows: f32,
  fadeRows: f32,
  cellDensity: f32,
  clock: f32,
  stopCount: f32,
  pulseProgress: f32,
  pulseOrigin: f32,
  animating: f32,
  _pad0: f32,
}

@group(0) @binding(0) var<uniform> u: RimUniforms;

@vertex fn vertexMain(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4f {
  var pos = array<vec2f, 3>(vec2f(-1.0, -3.0), vec2f(-1.0, 1.0), vec2f(3.0, 1.0));
  return vec4f(pos[idx], 0.0, 1.0);
}

fn attachedDistance(px: f32, py: f32, w: f32, h: f32, r: f32) -> f32 {
  if (py < 0.0) { return -1.0; }
  if (py < h - r) { return max(-px, px - w); }
  let cx = clamp(px, r, w - r);
  return length(vec2f(px - cx, max(py - h + r, 0.0))) - r;
}

fn contourDistance(p: vec2f, s: vec2f, corner: f32, mode: f32) -> f32 {
  let r = min(corner, min(s.x, s.y) * 0.5);
  if (mode < 0.5) {
    let q = abs(p - s * 0.5) - s * 0.5 + vec2f(r);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
  }
  if (mode < 1.5 || mode > 4.5) {
    return attachedDistance(p.x, p.y, s.x, s.y, r);
  }
  if (mode < 2.5) {
    return attachedDistance(p.x, s.y - p.y, s.x, s.y, r);
  }
  if (mode < 3.5) {
    return attachedDistance(p.y, p.x, s.y, s.x, r);
  }
  return attachedDistance(p.y, s.x - p.x, s.y, s.x, r);
}

fn hashCell(cx: f32, cy: f32, stepVal: f32) -> f32 {
  return fract(sin(cx * 12.9898 + cy * 78.233 + stepVal * 37.719) * 43758.5453);
}

fn encodeSrgb(c: vec3f) -> vec3f {
  return select(pow(max(c, vec3f(0.0)), vec3f(0.4166667)) * 1.055 - 0.055, c * 12.92, c <= vec3f(0.0031308));
}

fn paintRim(uv: vec2f) -> vec4f {
  let pixel = uv * u.boxSize;
  let pixelPoint = pixel - u.stripOrigin;
  let pixelDist = contourDistance(pixelPoint, u.stripSize, u.corner, u.edgeMode);
  if (pixelDist < 0.0) { return vec4f(0.0); }

  if (u.edgeMode > 4.5 && u.shoulder > 0.0) {
    let lip = min(u.shoulder, u.stripSize.y * 0.5);
    if (pixelPoint.y >= 0.0 && pixelPoint.y < lip) {
      let outside = lip * pow(1.0 - sqrt(pixelPoint.y / lip), 2.0);
      if (pixelPoint.x >= -outside && pixelPoint.x <= u.stripSize.x + outside) {
        return vec4f(0.0);
      }
    }
  }

  let pitch = max(1.0, u.cellPitch);
  let stepPitch = select(pitch, pitch * 0.5, u.pattern > 3.5 && u.pattern < 4.5);
  let cell = floor((pixel - u.stripOrigin) / vec2f(stepPitch));
  let samplePoint = select(
    pixel,
    (cell + vec2f(0.5)) * vec2f(stepPitch) + u.stripOrigin,
    u.pattern > 0.5,
  );
  let p = samplePoint - u.stripOrigin;
  let dist = select(
    pixelDist,
    contourDistance(p, u.stripSize, u.corner, u.edgeMode),
    u.pattern > 0.5,
  );
  if (dist < 0.0) { return vec4f(0.0); }

  var value: f32;
  if (u.pattern < 0.5) {
    let tail = max(1.0, u.reach + u.feather * 2.6);
    let power = max(1.0, 5.5 * u.feather / max(1.0, u.reach));
    value = pow(max(0.0, 1.0 - dist / tail), power);
  } else {
    let fall = max(0.0, dist / pitch - u.coreRows) / max(0.01, u.fadeRows);
    if (fall > 1.0) { return vec4f(0.0); }
    value = exp(-2.995732 * fall * fall);
  }

  let verticalAxis = u.edgeMode > 2.5 && u.edgeMode < 4.5;
  let axisCoord = select(samplePoint.x, samplePoint.y, verticalAxis);
  let axisSpan = max(1.0, select(u.boxSize.x, u.boxSize.y, verticalAxis));
  var location = clamp(axisCoord / axisSpan, 0.0, 1.0);
  let phase = u.clock / max(0.25, u.cycle);

  var gain = 1.0;
  var sheen = 0.0;
  var jitter = 0.0;
  let noiseStep = floor(phase * select(24.0, 35.2, u.motionKind > 4.5));

  if (u.animating > 0.5) {
    if (u.motionKind < 0.5) {
      gain = 1.0 - u.depth * (0.5 - 0.5 * cos(6.2831853 * phase));
    } else if (u.motionKind < 1.5) {
      location = 1.0 - abs(2.0 * fract(location * 0.5 + phase) - 1.0);
      let sheenOffset = (axisCoord / axisSpan - (fract(phase) * 1.5 - 0.25)) / 0.25;
      sheen = pow(cos(clamp(sheenOffset, -1.0, 1.0) * 1.5707963), 2.0) * 0.45;
    } else if (u.motionKind < 2.5) {
      let spanPad = 12.0 * pitch;
      let center = fract(phase) * (axisSpan + spanPad) - spanPad * 0.5;
      let offset = (axisCoord - center) / max(10.0, 3.0 * pitch);
      gain = 0.48 + 0.72 * exp(-offset * offset);
    } else if (u.motionKind < 3.5) {
      gain = 0.52 + 0.48 * (0.5 + 0.5 * sin(6.2831853 * (dist / max(4.0, 2.8 * pitch) - phase)));
    } else if (u.motionKind < 4.5) {
      let n = hashCell(cell.x, cell.y, noiseStep);
      let flash = hashCell(cell.x, cell.y, noiseStep + 53.0);
      gain = select(0.5 + 0.32 * n, 1.25, flash < 0.12);
      if (hashCell(cell.x, cell.y, noiseStep + 101.0) < 0.1) { jitter = 2.0; }
    } else {
      let boot = fract(phase) * 4.4;
      let maxReach = max(16.0, (u.coreRows + u.fadeRows) * pitch * 1.25);
      if (boot < 2.2) {
        let front = (boot / 2.2) * maxReach;
        gain = select(0.0, 1.0, dist < front);
        if (abs(dist - front) < 0.9 * pitch) { jitter = 9.0; }
      } else if (boot >= 3.6) {
        gain = 1.0 - (boot - 3.6) / 0.8;
      }
    }
  }

  var pulseMix = 0.0;
  var pulseBoost = 0.0;
  if (u.pulseProgress >= 0.0 && u.pulseProgress <= 1.0) {
    var dirCoord = uv.x;
    if (u.pulseOrigin > 0.5 && u.pulseOrigin < 1.5) { dirCoord = 1.0 - uv.x; }
    else if (u.pulseOrigin > 1.5 && u.pulseOrigin < 2.5) { dirCoord = uv.y; }
    else if (u.pulseOrigin > 2.5 && u.pulseOrigin < 3.5) { dirCoord = 1.0 - uv.y; }
    else if (u.pulseOrigin > 3.5) { dirCoord = length(uv - vec2f(0.5)) * 1.4142135; }
    let front = u.pulseProgress * 1.35 - 0.15;
    let wave = exp(-pow((dirCoord - front) / 0.22, 2.0));
    let decay = smoothstep(0.0, 0.08, u.pulseProgress)
      * exp(-2.8 * u.pulseProgress)
      * (1.0 - smoothstep(0.86, 1.0, u.pulseProgress));
    pulseBoost = wave * decay;
    pulseMix = clamp(pulseBoost * 1.15, 0.0, 0.9);
  }

  let baseValue = value;
  value = clamp(baseValue * gain + baseValue * pulseBoost * 1.1, 0.0, 1.0);
  if (value < 0.04) { return vec4f(0.0); }

  let gradLoc = clamp(location * u.stopCount - 0.5, 0.0, max(0.0, u.stopCount - 1.0));
  var rgb = mix(u.colorA.rgb, u.colorB.rgb, clamp(gradLoc, 0.0, 1.0));
  rgb = mix(rgb, u.colorC.rgb, clamp(gradLoc - 1.0, 0.0, 1.0));
  rgb = mix(rgb, u.colorD.rgb, clamp(gradLoc - 2.0, 0.0, 1.0));
  if (sheen > 0.0) { rgb = mix(rgb, vec3f(1.0), sheen); }
  if (pulseMix > 0.0) {
    let hotPulse = mix(u.pulseColor.rgb, vec3f(1.0), 0.35 * pulseBoost);
    rgb = mix(rgb, hotPulse, pulseMix);
  }

  var alpha = value;
  if (u.pattern > 0.5) {
    let local = (pixel - samplePoint) / vec2f(stepPitch);
    var bayer = array<f32, 16>(
      0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0,
      3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0
    );
    let bx = u32(i32(cell.x) & 3);
    let by = u32(i32(cell.y) & 3);
    let threshold = (bayer[by * 4u + bx] + 0.5) / 16.0;
    let shiftNoise = hashCell(cell.x, cell.y, noiseStep + 7.0);
    let shift = min(jitter * 2.0, floor(shiftNoise * (jitter * 2.0 + 1.0))) - jitter;

    if (u.pattern < 1.5) {
      let dotRadius = u.cellDensity * (0.07 + 0.45 * sqrt(value));
      alpha = 1.0 - smoothstep(dotRadius - 0.05, dotRadius, length(local));
    } else if (u.pattern > 3.5 && u.pattern < 4.5) {
      alpha = select(0.0, 0.45 + 0.55 * sqrt(value), 0.1 + 0.9 * value > threshold);
      alpha *= 1.0 - smoothstep(u.cellDensity * 0.28, u.cellDensity * 0.35, length(local));
    } else if (u.pattern > 2.5 && u.pattern < 3.5) {
      let level = clamp(clamp(floor(value * 4.0 + threshold - 0.5), 0.0, 3.0) + shift, 0.0, 3.0);
      let micro = floor((local + vec2f(0.5)) * vec2f(4.0));
      let mark = fract((micro.x + micro.y * 3.0) / 4.0);
      alpha = select(0.0, 0.45 + 0.55 * sqrt(value), mark < (level + 1.0) * 0.25);
      if (max(abs(local.x), abs(local.y)) > u.cellDensity * 0.5) { alpha = 0.0; }
    } else {
      var letter = u32(clamp(clamp(floor(value * 9.0 + threshold - 0.5), 0.0, 8.0) + shift, 0.0, 8.0));
      if (u.pattern > 4.5) { letter = select(9u, 10u, 0.1 + 0.9 * value > threshold); }
      let glyphPt = (local / max(0.1, u.cellDensity) + vec2f(0.5)) * vec2f(5.0, 7.0);
      if (any(glyphPt < vec2f(0.0)) || any(glyphPt >= vec2f(5.0, 7.0))) { return vec4f(0.0); }
      let bit = u32(floor(glyphPt.y)) * 5u + u32(floor(glyphPt.x));
      var lo = array<u32, 11>(
        134217728u, 138416256u, 1015808u, 32537600u, 139432064u,
        720353952u, 2515893578u, 438440307u, 2212165166u, 2738546222u, 2286031044u
      );
      var hi = array<u32, 11>(1u, 0u, 0u, 0u, 0u, 0u, 2u, 3u, 3u, 3u, 3u);
      let bits = select(lo[letter], hi[letter], bit >= 32u);
      alpha = f32((bits >> (bit % 32u)) & 1u) * (0.45 + 0.55 * sqrt(value));
      if (letter == 9u) { alpha *= 0.35; }
    }
  }

  let effectiveStrength = min(1.0, u.strength + pulseBoost * 0.35);
  return vec4f(rgb, clamp(alpha * effectiveStrength, 0.0, 1.0));
}

@fragment fn fragmentMain(@builtin(position) pos: vec4f) -> @location(0) vec4f {
  let color = paintRim(pos.xy / u.resolution);
  return vec4f(encodeSrgb(color.rgb) * color.a, color.a);
}
`;
