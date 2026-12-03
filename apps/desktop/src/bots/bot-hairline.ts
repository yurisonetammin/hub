import { borrowCanvas, giveBack } from "./scratch";

const buffers = new Map<
  string,
  { mask: ImageData; rows: Uint8Array; square: Uint8Array }
>();

/** Hardened square max-filter outline composited behind the frame at half strength. */
export function layHairline(
  context: CanvasRenderingContext2D,
  reach: number,
  light: boolean,
) {
  if (reach <= 0) return;
  const r = Math.floor(reach);
  const width = context.canvas.width;
  const height = context.canvas.height;
  const own = context.getImageData(0, 0, width, height).data;
  const size = `${width}x${height}`;
  let buffer = buffers.get(size);
  if (!buffer) {
    if (buffers.size >= 8) buffers.clear();
    buffer = {
      mask: context.createImageData(width, height),
      rows: new Uint8Array(width * height),
      square: new Uint8Array(width * height),
    };
    buffers.set(size, buffer);
  }
  const { mask, rows, square } = buffer;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let alpha = 0;
      for (let dx = Math.max(-r, -x); dx <= r && x + dx < width; dx++) {
        alpha = Math.max(alpha, own[(y * width + x + dx) * 4 + 3]);
      }
      rows[y * width + x] = alpha;
    }
  }
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      let alpha = 0;
      for (let dy = Math.max(-r, -y); dy <= r && y + dy < height; dy++) {
        alpha = Math.max(alpha, rows[(y + dy) * width + x]);
      }
      square[y * width + x] = alpha;
    }
  }
  const shade = light ? 255 : 0;
  const data = mask.data;
  for (let i = 0; i < width * height; i++) {
    const at = i * 4;
    data[at] = data[at + 1] = data[at + 2] = shade;
    data[at + 3] = Math.round(Math.min(255, square[i] * 3) * 0.5);
  }
  const { canvas } = borrowCanvas(width, height);
  canvas.getContext("2d")!.putImageData(mask, 0, 0);
  context.save();
  context.resetTransform();
  context.globalAlpha = 1;
  context.globalCompositeOperation = "destination-over";
  context.drawImage(canvas, 0, 0);
  context.restore();
  giveBack(canvas);
}
