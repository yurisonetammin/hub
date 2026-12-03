import type { BotSpec, Fin } from "./bot-spec";

/** Tangent discs fin geometry in body radii (y running down). */
export function finPath(fin: Fin, grown: number, raised: number): Path2D {
  const angle = ((fin.angle - fin.hand * raised) * Math.PI) / 180;
  const along = [Math.cos(angle), Math.sin(angle)];
  const across = [Math.sin(angle), -Math.cos(angle)];
  const length = fin.length * grown;
  const a = fin.root;
  const ra = fin.base * grown;
  const rb = fin.tip * grown;
  const b = [
    a[0] + along[0] * (length - rb) + across[0] * fin.sweep * grown,
    a[1] + along[1] * (length - rb) + across[1] * fin.sweep * grown,
  ];
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const d = Math.max(1e-6, Math.hypot(dx, dy));
  const s = Math.max(-1, Math.min(1, (ra - rb) / d));
  const c = Math.sqrt(1 - s * s);
  const toward = Math.atan2(dy, dx);
  const spread = Math.atan2(c, s);
  const path = new Path2D();
  let empty = true;
  const arc = (
    center: number[],
    radius: number,
    start: number,
    end: number,
  ) => {
    const count = Math.max(2, Math.ceil((end - start) / (Math.PI / 16)));
    for (let i = 0; i <= count; i++) {
      const a0 = start + ((end - start) * i) / count;
      const x = center[0] + radius * Math.cos(a0);
      const y = center[1] + radius * Math.sin(a0);
      if (empty) {
        path.moveTo(x, y);
        empty = false;
      } else path.lineTo(x, y);
    }
  };
  arc(b, rb, toward - spread, toward + spread);
  arc(a, ra, toward + spread, toward + 2 * Math.PI - spread);
  path.closePath();
  return path;
}

export function finSilhouette(spec: BotSpec): Path2D | null {
  const path = new Path2D();
  let any = false;
  for (const item of spec.decor ?? []) {
    if (item.kind === "fins") {
      for (const fin of item.fins) {
        path.addPath(
          finPath(fin, 1, 0),
          new DOMMatrix().translate(...spec.center).scale(spec.radius),
        );
        any = true;
      }
    }
  }
  return any ? path : null;
}
