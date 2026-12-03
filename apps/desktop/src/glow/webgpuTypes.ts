/**
 * Minimal local WebGPU type declarations & runtime guards so `tsc --noEmit`
 * passes cleanly without requiring `@webgpu/types` in package.json.
 */

export const GPU_BUFFER_USAGE_COPY_DST = 0x0008;
export const GPU_BUFFER_USAGE_UNIFORM = 0x0040;

export interface GPUDeviceLostInfoLike {
  readonly reason?: string;
  readonly message?: string;
}

export interface GPUQueueLike {
  writeBuffer(
    buffer: GPUBufferLike,
    bufferOffset: number,
    data: ArrayBufferView | ArrayBuffer,
  ): void;
  submit(commandBuffers: readonly unknown[]): void;
  onSubmittedWorkDone(): Promise<void>;
}

export interface GPUBufferLike {
  destroy(): void;
}

export interface GPUBindGroupLike {}

export interface GPURenderPipelineLike {
  getBindGroupLayout(index: number): unknown;
}

export interface GPUTextureLike {
  createView(): unknown;
}

export interface GPURenderPassEncoderLike {
  setPipeline(pipeline: GPURenderPipelineLike): void;
  setBindGroup(index: number, bindGroup: GPUBindGroupLike): void;
  draw(vertexCount: number): void;
  end(): void;
}

export interface GPUCommandEncoderLike {
  beginRenderPass(descriptor: {
    colorAttachments: readonly {
      view: unknown;
      clearValue: { r: number; g: number; b: number; a: number };
      loadOp: "clear" | "load";
      storeOp: "store" | "discard";
    }[];
  }): GPURenderPassEncoderLike;
  finish(): unknown;
}

export interface GPUDeviceLike {
  readonly queue: GPUQueueLike;
  readonly lost: Promise<GPUDeviceLostInfoLike>;
  createShaderModule(descriptor: { code: string }): unknown;
  createRenderPipelineAsync(descriptor: {
    layout: "auto";
    vertex: { module: unknown; entryPoint: string };
    fragment: {
      module: unknown;
      entryPoint: string;
      targets: readonly { format: string }[];
    };
  }): Promise<GPURenderPipelineLike>;
  createBuffer(descriptor: { size: number; usage: number }): GPUBufferLike;
  createBindGroup(descriptor: {
    layout: unknown;
    entries: readonly { binding: number; resource: { buffer: GPUBufferLike } }[];
  }): GPUBindGroupLike;
  createCommandEncoder(): GPUCommandEncoderLike;
}

export interface GPUAdapterLike {
  requestDevice(): Promise<GPUDeviceLike | null>;
}

export interface GPUCanvasContextLike {
  configure(config: {
    device: GPUDeviceLike;
    format: string;
    alphaMode?: "opaque" | "premultiplied";
  }): void;
  unconfigure(): void;
  getCurrentTexture(): GPUTextureLike;
}

export interface NavigatorGpuLike {
  requestAdapter(): Promise<GPUAdapterLike | null>;
  getPreferredCanvasFormat(): string;
}

/** Runtime guard returning `navigator.gpu` when WebGPU is available in this runtime. */
export function getNavigatorGpu(): NavigatorGpuLike | null {
  if (typeof navigator === "undefined") return null;
  const nav = navigator as Navigator & { gpu?: unknown };
  const gpu = nav.gpu;
  if (
    gpu &&
    typeof gpu === "object" &&
    typeof (gpu as NavigatorGpuLike).requestAdapter === "function" &&
    typeof (gpu as NavigatorGpuLike).getPreferredCanvasFormat === "function"
  ) {
    return gpu as NavigatorGpuLike;
  }
  return null;
}

/** Type-safe acquisition of a WebGPU canvas context. */
export function getWebGpuContext(
  canvas: HTMLCanvasElement,
): GPUCanvasContextLike | null {
  const ctx = canvas.getContext("webgpu") as unknown;
  if (
    ctx &&
    typeof ctx === "object" &&
    typeof (ctx as GPUCanvasContextLike).configure === "function" &&
    typeof (ctx as GPUCanvasContextLike).getCurrentTexture === "function"
  ) {
    return ctx as GPUCanvasContextLike;
  }
  return null;
}
