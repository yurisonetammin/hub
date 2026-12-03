import type { BotForm } from "./bot-form";
import type { Box } from "./bot-spec";
import type { BotMotion } from "./bot-motion";
import type { BotSign } from "./bot-state";
import { paintSign, signBox } from "./bot-signs";
import { layHairline } from "./bot-hairline";
import { group, reuseCanvas } from "./scratch";
import { ownEyes } from "./bot-eyes";
import { drawBody, drawHelper, morph } from "./bot-body";

const UNIT_BOX: Box = [0, 0, 1, 1];

export function botRenderLook(motion: BotMotion): string {
  const f = motion.face;
  const q = (v: number, steps: number) => Math.round(v * steps);
  return JSON.stringify([
    q(motion.morph, 60),
    q(motion.turn, 0.5),
    q(f.open, 40),
    q(f.look, 50),
    q(f.lookY, 50),
    q(f.wide, 50),
    q(f.happy, 30),
    q(f.lean, 30),
    q(f.crossed, 30),
    q(motion.kept.lift, 300),
    q(motion.kept.scale, 60),
    motion.limbs,
    motion.flap,
    motion.sign,
    motion.lit,
    motion.helper,
  ]);
}

function bare(
  context: CanvasRenderingContext2D,
  form: BotForm,
  motion: BotMotion,
  cache = false,
) {
  if (form.spec.ownEyes) {
    context.globalAlpha = 1 - motion.morph;
    context.drawImage(form.artwork, ...UNIT_BOX);
    if (motion.morph > 0) {
      group(
        context,
        motion.morph,
        (c) => {
          c.drawImage(form.stripped ?? form.artwork, ...UNIT_BOX);
          ownEyes(c, form.spec.ownEyes!, motion.face, form.ink);
        },
        "lighter",
      );
      if (motion.helper) drawHelper(context, form, motion.morph);
    }
  } else {
    drawBody(context, form, motion, cache);
  }
}

function canvasFor(side: number, outline: number, into?: HTMLCanvasElement) {
  const inner = Math.ceil(side * 1.6);
  const canvas = reuseCanvas(into, inner + outline * 2, inner + outline * 2);
  const context = canvas.getContext("2d")!;
  const unit = inner / 1.6;
  context.translate(outline + 0.3 * unit, outline + 0.3 * unit);
  context.scale(unit, unit);
  context.imageSmoothingEnabled = true;
  return { canvas, context };
}

/** Draws a procedural living bot frame into `into` (reused per mark). */
export function renderBot(
  form: BotForm,
  motion: BotMotion,
  side: number,
  outline = 0,
  into?: HTMLCanvasElement,
): HTMLCanvasElement {
  const { canvas, context } = canvasFor(side, outline, into);
  context.save();
  bare(context, form, motion, true);
  context.restore();
  context.resetTransform();
  if (motion.sign) {
    paintSign(
      context,
      motion.sign,
      signBox(form, side, outline),
      form.light,
      motion.lit,
      motion.sign === "ellipsis" || motion.sign === "z"
        ? morph(motion.morph).dressed
        : 1,
    );
  }
  if (outline > 0) layHairline(context, outline, form.light);
  return canvas;
}

export function renderLogo(
  form: BotForm,
  sign: BotSign | null,
  side: number,
  outline = 0,
): HTMLCanvasElement {
  const { canvas, context } = canvasFor(side, outline);
  context.drawImage(form.artwork, 0, 0, 1, 1);
  context.resetTransform();
  if (sign) paintSign(context, sign, signBox(form, side, outline), form.light);
  if (outline > 0) layHairline(context, outline, form.light);
  return canvas;
}
