import { PetSkinDefinition, SkinRenderContext } from "./types";

function renderAetherFox({
  ctx,
  cx,
  cy,
  t,
  state: st,
  isSleeping: sleepy,
  paused: isPaused,
  level: petLevel,
  accentColor: tierColor,
}: SkinRenderContext) {
  // Tail
  ctx.save();
  ctx.translate(cx + 28, cy + 20);
  ctx.rotate(Math.sin(t * (st === "CELEBRATE" ? 10 : 3)) * 0.22);
  ctx.fillStyle = st === "PANIC" ? "#ef4444" : "#7c3aed";
  ctx.beginPath();
  ctx.ellipse(12, 0, 18, 9, -0.3, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();

  // Body gradient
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
  ctx.beginPath();
  ctx.moveTo(cx - 28, cy - 18);
  ctx.lineTo(cx - 34, cy - 48 + earLift);
  ctx.lineTo(cx - 10, cy - 32);
  ctx.closePath();
  ctx.fill();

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

  // Level-based evolution visuals
  if (!isPaused && petLevel >= 3) {
    ctx.save();
    ctx.fillStyle = tierColor;
    ctx.shadowColor = tierColor;
    ctx.shadowBlur = 8;
    ctx.beginPath();
    ctx.moveTo(cx, cy - 31);
    ctx.lineTo(cx + 4.5, cy - 25);
    ctx.lineTo(cx, cy - 20);
    ctx.lineTo(cx - 4.5, cy - 25);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  }

  if (!isPaused && petLevel >= 5) {
    ctx.save();
    ctx.strokeStyle = tierColor;
    ctx.lineWidth = 2;
    ctx.globalAlpha = 0.85;
    ctx.beginPath();
    ctx.ellipse(
      cx,
      cy - 45 + Math.sin(t * 3) * 1.5,
      16,
      4.5,
      0,
      0,
      Math.PI * 2
    );
    ctx.stroke();
    ctx.restore();
  }

  if (!isPaused && petLevel >= 9) {
    ctx.save();
    ctx.fillStyle = "#fde047";
    ctx.beginPath();
    ctx.moveTo(cx - 12, cy - 34);
    ctx.lineTo(cx - 14, cy - 46);
    ctx.lineTo(cx - 5, cy - 39);
    ctx.lineTo(cx, cy - 49);
    ctx.lineTo(cx + 5, cy - 39);
    ctx.lineTo(cx + 14, cy - 46);
    ctx.lineTo(cx + 12, cy - 34);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  }

  if (!isPaused && petLevel >= 7) {
    const wispCount = petLevel >= 9 ? 3 : 2;
    for (let w = 0; w < wispCount; w++) {
      const ang = t * 2.1 + (w * Math.PI * 2) / wispCount;
      const wx = cx + Math.cos(ang) * 48;
      const wy = cy + Math.sin(ang) * 16;
      ctx.save();
      ctx.fillStyle = tierColor;
      ctx.globalAlpha = 0.85;
      ctx.beginPath();
      ctx.arc(wx, wy, 3, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  // Visor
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
}

export const AETHER_FOX_SKIN: PetSkinDefinition = {
  id: "aether-fox",
  name: "Aether Fox",
  subtitle: "Cáo năng lượng mặc định với visor & hào quang tiến hóa",
  badge: "Default",
  render: renderAetherFox,
};
