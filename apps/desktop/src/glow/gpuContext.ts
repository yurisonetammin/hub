import { RIM_UNIFORM_FLOATS, RIM_WGSL_SHADER, packRimUniforms } from "./shaders";
import type { GlowFrameParams } from "./types";
import {
  GPU_BUFFER_USAGE_COPY_DST,
  GPU_BUFFER_USAGE_UNIFORM,
  getNavigatorGpu,
  getWebGpuContext,
  type GPUBindGroupLike,
  type GPUBufferLike,
  type GPUCanvasContextLike,
  type GPUDeviceLike,
  type GPURenderPipelineLike,
} from "./webgpuTypes";

interface SharedGpuState {
  device: GPUDeviceLike;
  format: string;
  lostListeners: Set<() => void>;
  pipelinePromise: Promise<GPURenderPipelineLike> | null;
}

let sharedPromise: Promise<SharedGpuState | null> | null = null;
const spareCanvases: HTMLCanvasElement[] = [];

function takeGpuCanvas(): HTMLCanvasElement {
  return spareCanvases.pop() ?? document.createElement("canvas");
}

function returnGpuCanvas(canvas: HTMLCanvasElement): void {
  canvas.remove();
  if (spareCanvases.length < 8) {
    spareCanvases.push(canvas);
  }
}

/** Acquires the shared WebGPU device once per page; recovers cleanly after device loss. */
async function acquireSharedGpu(): Promise<SharedGpuState | null> {
  const navGpu = getNavigatorGpu();
  if (!navGpu) return null;
  if (!sharedPromise) {
    sharedPromise = (async () => {
      try {
        const adapter = await navGpu.requestAdapter();
        const device = await adapter?.requestDevice();
        if (!device) return null;
        const format = navGpu.getPreferredCanvasFormat();
        const state: SharedGpuState = {
          device,
          format,
          lostListeners: new Set(),
          pipelinePromise: null,
        };
        void device.lost.then(() => {
          sharedPromise = null;
          for (const listener of [...state.lostListeners]) listener();
          state.lostListeners.clear();
        });
        return state;
      } catch {
        return null;
      }
    })();
  }
  const result = await sharedPromise;
  if (!result) sharedPromise = null;
  return result;
}

async function getRimPipeline(state: SharedGpuState): Promise<GPURenderPipelineLike> {
  if (!state.pipelinePromise) {
    const module = state.device.createShaderModule({ code: RIM_WGSL_SHADER });
    state.pipelinePromise = state.device
      .createRenderPipelineAsync({
        layout: "auto",
        vertex: { module, entryPoint: "vertexMain" },
        fragment: {
          module,
          entryPoint: "fragmentMain",
          targets: [{ format: state.format }],
        },
      })
      .catch((err) => {
        state.pipelinePromise = null;
        throw err;
      });
  }
  return state.pipelinePromise;
}

export interface GpuRimPainter {
  resize(cssWidth: number, cssHeight: number, pixelWidth: number, pixelHeight: number): void;
  render(params: GlowFrameParams): void;
  dispose(): void;
}

export interface GpuRimPainterOptions {
  host: HTMLElement;
  initialParams: GlowFrameParams;
  onReady: () => void;
  onUnavailable: () => void;
}

/**
 * Mounts a transparent WebGPU canvas inside `host` and renders frames only when
 * `render()` or `resize()` is invoked (no internal animation loop).
 */
export function createGpuRimPainter(options: GpuRimPainterOptions): GpuRimPainter {
  const canvas = takeGpuCanvas();
  canvas.dataset.renderer = "webgpu";
  canvas.style.cssText = "display:block;width:100%;height:100%;pointer-events:none;";
  options.host.append(canvas);

  const uniforms = new Float32Array(RIM_UNIFORM_FLOATS);
  let latestParams = options.initialParams;
  let cssW = Math.max(1, options.host.clientWidth);
  let cssH = Math.max(1, options.host.clientHeight);
  let disposed = false;
  let readyNotified = false;
  let deviceRef: GPUDeviceLike | null = null;
  let contextRef: GPUCanvasContextLike | null = null;
  let pipelineRef: GPURenderPipelineLike | null = null;
  let bufferRef: GPUBufferLike | null = null;
  let bindGroupRef: GPUBindGroupLike | null = null;
  let unsubLost: (() => void) | null = null;

  const fail = () => {
    if (!disposed) options.onUnavailable();
  };

  const drawFrame = () => {
    if (
      disposed ||
      !deviceRef ||
      !contextRef ||
      !pipelineRef ||
      !bufferRef ||
      !bindGroupRef ||
      canvas.width < 1 ||
      canvas.height < 1
    ) {
      return;
    }
    try {
      packRimUniforms(uniforms, latestParams, canvas.width, canvas.height, cssW, cssH);
      deviceRef.queue.writeBuffer(bufferRef, 0, uniforms);
      const encoder = deviceRef.createCommandEncoder();
      const pass = encoder.beginRenderPass({
        colorAttachments: [
          {
            view: contextRef.getCurrentTexture().createView(),
            clearValue: { r: 0, g: 0, b: 0, a: 0 },
            loadOp: "clear",
            storeOp: "store",
          },
        ],
      });
      pass.setPipeline(pipelineRef);
      pass.setBindGroup(0, bindGroupRef);
      pass.draw(3);
      pass.end();
      deviceRef.queue.submit([encoder.finish()]);

      if (!readyNotified) {
        readyNotified = true;
        void deviceRef.queue.onSubmittedWorkDone().then(() => {
          if (!disposed) options.onReady();
        });
      }
    } catch {
      fail();
    }
  };

  void (async () => {
    const shared = await acquireSharedGpu();
    if (disposed) return;
    const ctx = getWebGpuContext(canvas);
    if (!shared || !ctx) {
      fail();
      return;
    }
    try {
      ctx.configure({
        device: shared.device,
        format: shared.format,
        alphaMode: "premultiplied",
      });
      const pipeline = await getRimPipeline(shared);
      if (disposed) {
        ctx.unconfigure();
        return;
      }
      const buffer = shared.device.createBuffer({
        size: uniforms.byteLength,
        usage: GPU_BUFFER_USAGE_UNIFORM | GPU_BUFFER_USAGE_COPY_DST,
      });
      const bindGroup = shared.device.createBindGroup({
        layout: pipeline.getBindGroupLayout(0),
        entries: [{ binding: 0, resource: { buffer } }],
      });

      const onLost = () => {
        deviceRef = null;
        pipelineRef = null;
        fail();
      };
      shared.lostListeners.add(onLost);
      unsubLost = () => shared.lostListeners.delete(onLost);

      deviceRef = shared.device;
      contextRef = ctx;
      pipelineRef = pipeline;
      bufferRef = buffer;
      bindGroupRef = bindGroup;

      if (canvas.width > 0 && canvas.height > 0) {
        drawFrame();
      }
    } catch {
      fail();
    }
  })();

  return {
    resize(nextCssW, nextCssH, pixelW, pixelH) {
      if (disposed) return;
      cssW = Math.max(1, nextCssW);
      cssH = Math.max(1, nextCssH);
      const w = Math.max(1, Math.round(pixelW));
      const h = Math.max(1, Math.round(pixelH));
      if (canvas.width !== w) canvas.width = w;
      if (canvas.height !== h) canvas.height = h;
      drawFrame();
    },
    render(params) {
      if (disposed) return;
      latestParams = params;
      drawFrame();
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      unsubLost?.();
      unsubLost = null;
      bufferRef?.destroy();
      bufferRef = null;
      try {
        contextRef?.unconfigure();
      } catch {
        // Ignore errors if device was already lost.
      }
      contextRef = null;
      deviceRef = null;
      pipelineRef = null;
      bindGroupRef = null;
      returnGpuCanvas(canvas);
    },
  };
}
