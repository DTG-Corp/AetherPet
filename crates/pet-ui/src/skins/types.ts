import { PetAnimationState } from "../types";

export type PetSkinId = "aether-fox" | "jp-schoolgirl";

export interface SkinRenderContext {
  ctx: CanvasRenderingContext2D;
  width: number;
  height: number;
  cx: number;
  cy: number;
  t: number;
  state: PetAnimationState;
  tps: number;
  isSleeping: boolean;
  paused: boolean;
  level: number;
  accentColor: string;
}

export interface PetSkinDefinition {
  id: PetSkinId;
  name: string;
  subtitle: string;
  badge: string;
  render: (params: SkinRenderContext) => void;
}
