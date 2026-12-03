/** Reusable offscreen scratch canvases to avoid per-frame bitmap churn. */
const spare: HTMLCanvasElement[] = [];

export function borrowCanvas(width: number, height: number) {
  const canvas = spare.pop() ?? document.createElement("canvas");
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const context = canvas.getContext("2d")!;
  context.setTransform(1, 0, 0, 1, 0, 0);
  context.clearRect(0, 0, width, height);
  context.save();
  return { canvas, context };
}

export function giveBack(canvas: HTMLCanvasElement) {
  canvas.getContext("2d")!.restore();
  if (spare.length < 8) spare.push(canvas);
}

export function reuseCanvas(
  canvas: HTMLCanvasElement | undefined,
  width: number,
  height: number,
) {
  if (!canvas) {
    const fresh = document.createElement("canvas");
    fresh.width = width;
    fresh.height = height;
    return fresh;
  }
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  } else {
    const context = canvas.getContext("2d")!;
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.globalAlpha = 1;
    context.globalCompositeOperation = "source-over";
    context.clearRect(0, 0, width, height);
  }
  return canvas;
}

export function group(
  context: CanvasRenderingContext2D,
  alpha: number,
  draw: (c: CanvasRenderingContext2D) => void,
  operation: GlobalCompositeOperation = "source-over",
) {
  const { canvas, context: c } = borrowCanvas(
    context.canvas.width,
    context.canvas.height,
  );
  c.setTransform(context.getTransform());
  draw(c);
  context.save();
  context.resetTransform();
  context.globalAlpha = alpha;
  context.globalCompositeOperation = operation;
  context.drawImage(canvas, 0, 0);
  context.restore();
  giveBack(canvas);
}

export function releaseCanvas(canvas: HTMLCanvasElement | null | undefined) {
  if (canvas) {
    canvas.width = 0;
    canvas.height = 0;
  }
}
