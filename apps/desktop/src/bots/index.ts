export { BotActor, type BotActorOptions, type BotActorStep, type BotRendererKind } from "./bot-actor";
export { getAgentArtwork } from "./bot-artwork";
export { makeForm, formOutline, type BotForm } from "./bot-form";
export { BotMotion, type MotionSpec } from "./bot-motion";
export { BOT_FPS, BotPace, SplitMix } from "./bot-pace";
export {
  aimFromRect,
  getPointerSnapshot,
  subscribePointer,
  type PointerSnapshot,
} from "./bot-pointer";
export { botRenderLook, renderBot, renderLogo } from "./bot-renderer";
export { botSpecForAgent, botSpecs, type BotSpec } from "./bot-spec";
export {
  BOT_EVENT_FRESHNESS,
  BOT_SIGNS,
  badgeSign,
  botPhaseState,
  botState,
  classifyRunningActivity,
  cueForStatusTransition,
  isAttention,
  isCalm,
  isWorking,
  mapSessionToBotState,
  sameBotState,
  shownSign,
  staysInPlace,
  stillSign,
} from "./bot-state";
export { ClawdBaker, clawdGrain, drawsClawdSprites, type SpritePicture } from "./clawd";
export { ClawdActor, type ClawdActorFrame, type ClawdActorOptions } from "./clawd-actor";
export { loadClawd, decodeClawdTable, canonicalClawdFrame, type ClawdSheet } from "./clawd-sheet";
export { clock, paintMark, type MarkInput } from "./mark-painter";
export { releaseCanvas } from "./scratch";
export type {
  BotAgent,
  BotBadge,
  BotCard,
  BotCue,
  BotEvent,
  BotFacing,
  BotLook,
  BotPaceTier,
  BotPhase,
  BotSign,
  BotState,
  BotStatusInput,
  BotTool,
  PointerPosition,
} from "./types";
