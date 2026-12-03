// DPR-aware Canvas 2D mark loop with tiered 24/12/6 fps pacing, reduced-motion
// static fallback, visibility pause, and shared cursor eye tracking.
import type { BotActor } from "./bot-actor";
import type { BotForm } from "./bot-form";
import type { ClawdSheet } from "./clawd-sheet";
import type { ClawdActorFrame } from "./clawd-actor";
import { drawsClawdSprites } from "./clawd";
import { stillSign } from "./bot-state";
import { botRenderLook, renderBot, renderLogo } from "./bot-renderer";
import { BotPace } from "./bot-pace";
import { aimFromRect, subscribePointer } from "./bot-pointer";
import type { PointerPosition } from "./types";

export const clock = () => performance.now() / 1000;

export interface MarkInput {
  size: number;
  enabled: boolean;
  reducedMotion: boolean;
  pointer?: PointerPosition | null;
  outline: number;
}

export interface PaintMarkParams {
  container: HTMLElement | null;
  actor: BotActor;
  isClaude: boolean;
  light: boolean;
  form: BotForm;
  getSheet: () => ClawdSheet | null;
  props: { readonly current: MarkInput };
  onReady: () => void;
}

export function paintMark(
  canvas: HTMLCanvasElement,
  ctx: CanvasRenderingContext2D,
  {
    container,
    actor,
    isClaude,
    light,
    form,
    getSheet,
    props,
    onReady,
  }: PaintMarkParams,
) {
  let disposed = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const media =
    typeof matchMedia === "function"
      ? matchMedia("(prefers-reduced-motion: reduce)")
      : null;

  let imageKey = "";
  let image: HTMLCanvasElement | null = null;
  let paintedKey = "";
  let layoutKey = "";
  let placed = "";
  let opacity = -1;
  let announced = false;
  let scheduledDue = Infinity;
  let cachedRect: DOMRect | null = null;
  let rectUpdatedAt = -Infinity;
  let lastAim: readonly [number, number] = [0, 0];
  const logos = new Map<string, HTMLCanvasElement>();

  const cancelTimer = () => {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
    scheduledDue = Infinity;
  };

  const readAim = (now: number): readonly [number, number] => {
    if (!container) return [0, 0];
    if (!cachedRect || now - rectUpdatedAt > 0.2) {
      cachedRect = container.getBoundingClientRect();
      rectUpdatedAt = now;
    }
    return aimFromRect(cachedRect, props.current.pointer);
  };

  const arm = (due: number) => {
    if (!Number.isFinite(due)) {
      cancelTimer();
      return;
    }
    if (timer !== undefined && Math.abs(due - scheduledDue) < 0.002) return;
    cancelTimer();
    scheduledDue = due;
    timer = setTimeout(
      () => {
        timer = undefined;
        scheduledDue = Infinity;
        step();
      },
      Math.max(4, (due - clock()) * 1000),
    );
  };

  const step = () => {
    if (disposed) return;
    if (typeof document !== "undefined" && document.hidden) {
      cancelTimer();
      return;
    }
    const now = clock();
    const input = props.current;
    const scale = Math.max(1, window.devicePixelRatio || 1);
    const side = input.size * scale;
    const hair = input.outline * scale;
    const pad = isClaude ? Math.ceil(side * 0.3) : 0;
    const extent = Math.ceil(side * 1.6) + hair * 2 + pad * 2;
    const layout = `${side}:${scale}:${hair}:${extent}`;
    const still = Boolean(media?.matches || input.reducedMotion || !input.enabled);
    const sheet = getSheet();
    const sprites = Boolean(
      isClaude && sheet && drawsClawdSprites(input.size, scale),
    );
    const aim = still ? ([0, 0] as const) : readAim(now);
    lastAim = aim;

    if (!still) actor.selectRenderer(sprites ? "clawd" : "procedural");

    if (layout !== layoutKey) {
      layoutKey = layout;
      actor.invalidate();
      if (canvas.width !== extent || canvas.height !== extent) {
        canvas.width = canvas.height = extent;
      }
      const cssExtent = `${extent / scale}px`;
      const cssOffset = `${-(extent / scale - input.size) / 2}px`;
      canvas.style.width = canvas.style.height = cssExtent;
      canvas.style.left = canvas.style.top = cssOffset;
      paintedKey = "";
      imageKey = "";
      logos.clear();
    }

    if (!still && now < actor.due - 0.004) {
      arm(actor.due);
      return;
    }

    const result = still
      ? null
      : actor.step(now, aim, sprites ? "clawd" : "procedural");
    const frame: ClawdActorFrame | null = result?.frame ?? null;

    const look = still
      ? `still:${stillSign(actor.state)}:${actor.state.look}`
      : sprites && frame
        ? `clawd:${JSON.stringify([frame.front, frame.back, frame.frontOpacity, frame.backOpacity, frame.opacity])}`
        : `body:${botRenderLook(actor.motion)}`;
    const nextPaint = `${layout}:${look}`;
    const pose = !still && !sprites ? actor.motion.pose : null;
    const transform = pose
      ? `translate(${pose.x * input.size}px, ${(pose.y + pose.footing) * input.size}px) rotate(${pose.rotation}deg) scale(${pose.scaleX}, ${pose.scaleY}) translateY(${-pose.footing * input.size}px)`
      : "none";
    if (transform !== placed) {
      canvas.style.transform = transform;
      placed = transform;
    }
    const alpha = still
      ? 1
      : sprites && frame
        ? frame.opacity
        : actor.motion.opacity;
    if (alpha !== opacity) {
      canvas.style.opacity = String(alpha);
      opacity = alpha;
    }

    if (nextPaint !== paintedKey) {
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      ctx.clearRect(0, 0, extent, extent);
      ctx.globalAlpha = 1;
      const drawLogo = (sign: ReturnType<typeof stillSign>) => {
        const logoKey = sign ?? "logo";
        let logo = logos.get(logoKey);
        if (!logo) {
          logo = renderLogo(form, sign, side, hair);
          logos.set(logoKey, logo);
        }
        ctx.drawImage(logo, pad, pad);
      };

      if (still) {
        // Static living bot frame with zero animation loop for reduced motion.
        actor.motion.morph = 1;
        actor.motion.sign = stillSign(actor.state);
        image = renderBot(form, actor.motion, side, hair, image ?? undefined);
        ctx.drawImage(image, pad, pad);
      } else if (sprites && frame) {
        const drawLayer = (seen: ClawdActorFrame["front"], layerAlpha: number) => {
          if (layerAlpha <= 0) return;
          ctx.globalAlpha = layerAlpha * frame.opacity;
          const baked =
            seen.picture &&
            actor.clawd.baker?.image(
              seen.picture,
              input.size,
              scale,
              extent,
              light,
              hair,
            );
          if (baked) ctx.drawImage(baked, 0, 0);
          else drawLogo(seen.sign ?? null);
        };
        if (frame.back) drawLayer(frame.back, frame.backOpacity);
        drawLayer(frame.front, frame.frontOpacity);
        ctx.globalAlpha = 1;
      } else {
        const nextImg = `${botRenderLook(actor.motion)}:${side}:${hair}`;
        if (nextImg !== imageKey) {
          image = renderBot(form, actor.motion, side, hair, image ?? undefined);
          imageKey = nextImg;
        }
        if (image) ctx.drawImage(image, pad, pad);
      }
      paintedKey = nextPaint;
    }

    if (!announced) {
      announced = true;
      onReady();
    }
    if (still) cancelTimer();
    else arm(result!.due);
  };

  const wake = (aimOnly = false) => {
    if (disposed) return;
    if (media?.matches || props.current.reducedMotion || !props.current.enabled) {
      if (!aimOnly) {
        actor.invalidate();
        step();
      }
      return;
    }
    const now = clock();
    if (aimOnly) {
      const nextAim = readAim(now);
      if (Math.hypot(nextAim[0] - lastAim[0], nextAim[1] - lastAim[1]) < 0.025) {
        return;
      }
      // Wake calm/sleeping bots up to 12fps following pace so eye tracking stays smooth.
      const followDue = BotPace.next(now, BotPace.following);
      if (actor.due > followDue + 0.004) {
        actor.invalidate();
        arm(followDue);
      }
      return;
    }
    actor.invalidate();
    step();
  };

  const invalidateRect = () => {
    rectUpdatedAt = -Infinity;
    step();
  };

  const onVisibility = () => {
    if (document.hidden) cancelTimer();
    else {
      actor.invalidate();
      step();
    }
  };

  const unsubPointer = subscribePointer(() => wake(true));
  media?.addEventListener("change", invalidateRect);
  window.addEventListener("resize", invalidateRect, { passive: true });
  document.addEventListener("visibilitychange", onVisibility);

  step();

  return {
    wake,
    dispose() {
      disposed = true;
      cancelTimer();
      unsubPointer();
      media?.removeEventListener("change", invalidateRect);
      window.removeEventListener("resize", invalidateRect);
      document.removeEventListener("visibilitychange", onVisibility);
    },
  };
}
