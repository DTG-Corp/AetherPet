import React, { useEffect, useRef } from "react";
import { PetAnimationState } from "../types";

interface PetCanvasProps {
  state: PetAnimationState;
  tps: number;
  isSleeping: boolean;
  paused: boolean;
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

export const PetCanvas: React.FC<PetCanvasProps> = ({
  state,
  tps,
  isSleeping,
  paused,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stateRef = useRef({ state, tps, isSleeping, paused });
  stateRef.current = { state, tps, isSleeping, paused };

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const dpr = window.devicePixelRatio || 1;
    const width = 180;
    const height = 180;
    canvas.width = width * dpr;
    canvas.height = height * dpr;
    ctx.scale(dpr, dpr);

    const orbs: Orb[] = [];
    const smokes: Smoke[] = [];
    let rafId = 0;
    let startTime = performance.now();

    const render = (now: number) => {
      const t = (now - startTime) / 1000;
      const { state: st, tps: currentTps, isSleeping: sleepy, paused: isPaused } =
        stateRef.current;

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

      // Tail
      ctx.save();
      ctx.translate(cx + 28, cy + 20);
      ctx.rotate(Math.sin(t * (st === "CELEBRATE" ? 10 : 3)) * 0.22);
      ctx.fillStyle = st === "PANIC" ? "#ef4444" : "#7c3aed";
      ctx.beginPath();
      ctx.ellipse(12, 0, 18, 9, -0.3, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();

      // Body
      const bodyGrad = ctx.createLinearGradient(cx - 32, cy - 35, cx + 32, cy + 38);
      if (st === "PANIC") {
        bodyGrad.addColorStop(0, "#f87171");
        bodyGrad.addColorStop(1, "#b91c1c");
      } else if (isPaused) {
        bodyGrad.addColorStop(0, "#94a3b8");
        bodyGrad.addColorStop(1, "#475569");
      } else {
        bodyGrad.addColorStop(0, "#a78bfa");
        bodyGrad.addColorStop(1, "#5b21b6");
      }

      // Ears
      const earLift = st === "CATCHING" ? -6 : 0;
      ctx.fillStyle = st === "PANIC" ? "#dc2626" : "#6d28d9";
      // Left ear
      ctx.beginPath();
      ctx.moveTo(cx - 28, cy - 18);
      ctx.lineTo(cx - 34, cy - 48 + earLift);
      ctx.lineTo(cx - 10, cy - 32);
      ctx.closePath();
      ctx.fill();
      // Right ear
      ctx.beginPath();
      ctx.moveTo(cx + 28, cy - 18);
      ctx.lineTo(cx + 34, cy - 48 + earLift);
      ctx.lineTo(cx + 10, cy - 32);
      ctx.closePath();
      ctx.fill();

      // Main rounded body/head
      ctx.fillStyle = bodyGrad;
      ctx.beginPath();
      ctx.roundRect(cx - 36, cy - 34, 72, 66, 30);
      ctx.fill();

      // Belly/Face visor
      ctx.fillStyle = "rgba(15, 23, 42, 0.85)";
      ctx.beginPath();
      ctx.roundRect(cx - 26, cy - 18, 52, 30, 14);
      ctx.fill();

      // Eyes
      const blink = Math.sin(t * 1.4) > 0.96 || sleepy || isPaused;
      ctx.fillStyle =
        st === "PANIC"
          ? "#fca5a5"
          : st === "EATING_TOKENS"
          ? "#38bdf8"
          : st === "CELEBRATE"
          ? "#34d399"
          : "#e0e7ff";

      if (blink) {
        ctx.fillRect(cx - 17, cy - 5, 10, 2.5);
        ctx.fillRect(cx + 7, cy - 5, 10, 2.5);
      } else {
        const eyeRadius = st === "CATCHING" ? 5.5 : 4.5;
        ctx.beginPath();
        ctx.arc(cx - 12, cy - 4, eyeRadius, 0, Math.PI * 2);
        ctx.arc(cx + 12, cy - 4, eyeRadius, 0, Math.PI * 2);
        ctx.fill();
      }

      // Mouth
      ctx.strokeStyle = "#f8fafc";
      ctx.lineWidth = 2;
      ctx.beginPath();
      if (st === "EATING_TOKENS") {
        const open = 3 + Math.abs(Math.sin(t * 18)) * 5;
        ctx.fillStyle = "#0ea5e9";
        ctx.ellipse(cx, cy + 6, 6, open, 0, 0, Math.PI * 2);
        ctx.fill();
      } else if (st === "PANIC") {
        ctx.arc(cx, cy + 10, 6, Math.PI, 0);
        ctx.stroke();
      } else if (st === "CELEBRATE") {
        ctx.arc(cx, cy + 4, 6, 0, Math.PI);
        ctx.stroke();
      } else {
        ctx.moveTo(cx - 4, cy + 6);
        ctx.lineTo(cx + 4, cy + 6);
        ctx.stroke();
      }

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

      rafId = requestAnimationFrame(render);
    };

    rafId = requestAnimationFrame(render);
    return () => cancelAnimationFrame(rafId);
  }, []);

  return (
    <canvas
      ref={canvasRef}
      style={{ width: 180, height: 180, display: "block", pointerEvents: "none" }}
    />
  );
};
