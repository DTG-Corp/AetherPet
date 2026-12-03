import React, { useEffect, useRef } from "react";
import { PetAnimationState } from "../types";
import { DEFAULT_PET_SKIN_ID, getPetSkin } from "../skins/registry";
import { PetSkinId } from "../skins/types";

interface PetCanvasProps {
  state: PetAnimationState;
  tps: number;
  isSleeping: boolean;
  paused: boolean;
  level?: number;
  accentColor?: string;
  justLeveledUp?: boolean;
  skinId?: PetSkinId;
  size?: number;
}

interface Orb {
  x: number;
  y: number;
  vx: number;
  vy: number;
  radius: number;
  alpha: number;
}

interface Smoke {
  x: number;
  y: number;
  vy: number;
  radius: number;
  alpha: number;
}

interface Sparkle {
  x: number;
  y: number;
  vx: number;
  vy: number;
  size: number;
  alpha: number;
  color: string;
}

export const PetCanvas: React.FC<PetCanvasProps> = ({
  state,
  tps,
  isSleeping,
  paused,
  level = 1,
  accentColor = "#a78bfa",
  justLeveledUp = false,
  skinId = DEFAULT_PET_SKIN_ID,
  size = 180,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stateRef = useRef({
    state,
    tps,
    isSleeping,
    paused,
    level,
    accentColor,
    justLeveledUp,
    skinId,
  });
  stateRef.current = {
    state,
    tps,
    isSleeping,
    paused,
    level,
    accentColor,
    justLeveledUp,
    skinId,
  };

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const width = 180;
    const height = 180;
    const renderScale = size / width;
    canvas.width = size * dpr;
    canvas.height = size * dpr;
    ctx.scale(dpr * renderScale, dpr * renderScale);

    const orbs: Orb[] = [];
    const smokes: Smoke[] = [];
    const sparkles: Sparkle[] = [];
    let rafId = 0;
    let startTime = performance.now();

    const render = (now: number) => {
      const t = (now - startTime) / 1000;
      const {
        state: st,
        tps: currentTps,
        isSleeping: sleepy,
        paused: isPaused,
        level: petLevel,
        accentColor: tierColor,
        justLeveledUp: levelUpBurst,
        skinId: currentSkinId,
      } = stateRef.current;

      ctx.clearRect(0, 0, width, height);

      // Spawn token orbs when eating tokens
      if (st === "EATING_TOKENS") {
        const spawnProb = Math.min(0.45, 0.08 + currentTps / 180);
        if (Math.random() < spawnProb) {
          const angle = (Math.random() - 0.5) * 1.4;
          orbs.push({
            x: 15 + Math.random() * 20,
            y: 95 + Math.sin(angle) * 35,
            vx: 2.2 + Math.min(3.5, currentTps / 40),
            vy: (96 - (95 + Math.sin(angle) * 35)) * 0.04,
            radius: 3 + Math.random() * 2.5,
            alpha: 1,
          });
        }
      }

      // Spawn smoke puffs when panicking
      if (st === "PANIC" && Math.random() < 0.18) {
        smokes.push({
          x: 75 + (Math.random() - 0.5) * 36,
          y: 44,
          vy: -0.9 - Math.random() * 0.6,
          radius: 5 + Math.random() * 5,
          alpha: 0.75,
        });
      }

      // Spawn celebratory sparkles on level up
      if (levelUpBurst && Math.random() < 0.38) {
        const angle = Math.random() * Math.PI * 2;
        const speed = 1.1 + Math.random() * 1.8;
        const palette = ["#fde047", "#34d399", "#38bdf8", tierColor];
        sparkles.push({
          x: width / 2 + (Math.random() - 0.5) * 24,
          y: height / 2 + (Math.random() - 0.5) * 24,
          vx: Math.cos(angle) * speed,
          vy: Math.sin(angle) * speed - 0.8,
          size: 2 + Math.random() * 2.5,
          alpha: 1,
          color: palette[Math.floor(Math.random() * palette.length)],
        });
      }

      const cx = width / 2 + (st === "PANIC" ? Math.sin(t * 42) * 2.5 : 0);
      const bob =
        st === "CELEBRATE"
          ? -Math.abs(Math.sin(t * 8)) * 12
          : st === "CATCHING"
          ? -4
          : Math.sin(t * 2.5) * 2.5;
      const cy = height / 2 + 10 + bob;

      // Soft ambient glow behind pet
      const glow = ctx.createRadialGradient(cx, cy, 10, cx, cy, 66);
      const glowColor =
        st === "PANIC"
          ? "rgba(239, 68, 68, 0.35)"
          : st === "EATING_TOKENS"
          ? "rgba(56, 189, 248, 0.35)"
          : st === "CELEBRATE"
          ? "rgba(52, 211, 153, 0.35)"
          : isPaused
          ? "rgba(148, 163, 184, 0.18)"
          : "rgba(139, 92, 246, 0.25)";
      glow.addColorStop(0, glowColor);
      glow.addColorStop(1, "rgba(0, 0, 0, 0)");
      ctx.fillStyle = glow;
      ctx.beginPath();
      ctx.arc(cx, cy, 66, 0, Math.PI * 2);
      ctx.fill();

      // Render selected pet skin
      const skin = getPetSkin(currentSkinId);
      skin.render({
        ctx,
        width,
        height,
        cx,
        cy,
        t,
        state: st,
        tps: currentTps,
        isSleeping: sleepy,
        paused: isPaused,
        level: petLevel,
        accentColor: tierColor,
      });

      // Sleeping Zzz
      if (sleepy && st === "IDLE" && !isPaused) {
        ctx.fillStyle = "rgba(226, 232, 240, 0.85)";
        ctx.font = "bold 12px system-ui, sans-serif";
        const zOffset = (t * 12) % 18;
        ctx.fillText("Z", cx + 28, cy - 26 - zOffset);
        ctx.font = "bold 10px system-ui, sans-serif";
        ctx.fillText("z", cx + 38, cy - 34 - zOffset * 0.8);
      }

      // Update & draw token orbs
      for (let i = orbs.length - 1; i >= 0; i--) {
        const o = orbs[i];
        o.x += o.vx;
        o.y += o.vy;
        if (o.x >= cx - 4) {
          orbs.splice(i, 1);
          continue;
        }
        ctx.fillStyle = `rgba(56, 189, 248, ${o.alpha})`;
        ctx.beginPath();
        ctx.arc(o.x, o.y, o.radius, 0, Math.PI * 2);
        ctx.fill();
      }

      // Update & draw panic smoke
      for (let i = smokes.length - 1; i >= 0; i--) {
        const s = smokes[i];
        s.y += s.vy;
        s.alpha -= 0.015;
        if (s.alpha <= 0) {
          smokes.splice(i, 1);
          continue;
        }
        ctx.fillStyle = `rgba(203, 213, 225, ${s.alpha})`;
        ctx.beginPath();
        ctx.arc(s.x, s.y, s.radius, 0, Math.PI * 2);
        ctx.fill();
      }

      // Update & draw level-up sparkles
      for (let i = sparkles.length - 1; i >= 0; i--) {
        const sp = sparkles[i];
        sp.x += sp.vx;
        sp.y += sp.vy;
        sp.vy += 0.04;
        sp.alpha -= 0.022;
        if (sp.alpha <= 0) {
          sparkles.splice(i, 1);
          continue;
        }
        ctx.save();
        ctx.globalAlpha = sp.alpha;
        ctx.fillStyle = sp.color;
        ctx.beginPath();
        ctx.arc(sp.x, sp.y, sp.size, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      }

      rafId = requestAnimationFrame(render);
    };

    rafId = requestAnimationFrame(render);
    return () => cancelAnimationFrame(rafId);
  }, [size]);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: size, height: size, display: "block", pointerEvents: "none" }}
    />
  );
};
