import { PetSkinDefinition, SkinRenderContext } from "./types";

function renderJpSchoolgirl({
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
  const hairMain = isPaused ? "#64748b" : "#1e1b4b";
  const hairDark = isPaused ? "#475569" : "#0f0d2e";
  const hairHighlight = isPaused ? "#94a3b8" : "#4338ca";
  const skinColor = isPaused ? "#e2e8f0" : "#ffe4d6";
  const skinShadow = isPaused ? "#cbd5e1" : "#f8c4ab";
  const uniformNavy = isPaused ? "#475569" : "#1e3a8a";
  const uniformDark = isPaused ? "#334155" : "#172554";
  const ribbonColor =
    st === "PANIC" ? "#ef4444" : isPaused ? "#94a3b8" : "#f43f5e";

  const headX = cx;
  const headY = cy - 16 + (sleepy && st === "IDLE" ? Math.sin(t * 2) * 1.5 + 3 : 0);
  const sway = Math.sin(t * (st === "CELEBRATE" ? 8 : 2.6)) * (st === "PANIC" ? 4 : 2.2);

  // 1. Back hair & twin tails
  ctx.save();
  ctx.fillStyle = hairDark;
  // Back hair silhouette
  ctx.beginPath();
  ctx.ellipse(headX, headY + 2, 27, 25, 0, 0, Math.PI * 2);
  ctx.fill();

  // Left twin tail
  ctx.save();
  ctx.translate(headX - 24, headY - 4);
  ctx.rotate(0.25 + sway * 0.04);
  ctx.fillStyle = hairMain;
  ctx.beginPath();
  ctx.moveTo(0, 0);
  ctx.quadraticCurveTo(-16, 12, -12, 34);
  ctx.quadraticCurveTo(-4, 28, 4, 8);
  ctx.closePath();
  ctx.fill();
  ctx.restore();

  // Right twin tail
  ctx.save();
  ctx.translate(headX + 24, headY - 4);
  ctx.rotate(-0.25 - sway * 0.04);
  ctx.fillStyle = hairMain;
  ctx.beginPath();
  ctx.moveTo(0, 0);
  ctx.quadraticCurveTo(16, 12, 12, 34);
  ctx.quadraticCurveTo(4, 28, -4, 8);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
  ctx.restore();

  // Twin-tail ties
  ctx.fillStyle = petLevel >= 7 && !isPaused ? tierColor : ribbonColor;
  ctx.beginPath();
  ctx.arc(headX - 23, headY - 4, 3.5, 0, Math.PI * 2);
  ctx.arc(headX + 23, headY - 4, 3.5, 0, Math.PI * 2);
  ctx.fill();

  // 2. Legs & Shoes
  const legKick = st === "CELEBRATE" ? Math.sin(t * 14) * 3 : 0;
  ctx.fillStyle = skinColor;
  ctx.fillRect(cx - 10, cy + 34, 6, 14 + legKick);
  ctx.fillRect(cx + 4, cy + 34, 6, 14 - legKick);

  // White socks
  ctx.fillStyle = "#f8fafc";
  ctx.fillRect(cx - 10, cy + 41, 6, 8 + legKick);
  ctx.fillRect(cx + 4, cy + 41, 6, 8 - legKick);

  // Loafers
  ctx.fillStyle = "#451a03";
  ctx.beginPath();
  ctx.roundRect(cx - 12, cy + 47 + legKick, 9, 5, 2.5);
  ctx.roundRect(cx + 3, cy + 47 - legKick, 9, 5, 2.5);
  ctx.fill();

  // 3. Arms (behind/beside torso)
  const armWave =
    st === "CELEBRATE"
      ? -0.9 + Math.sin(t * 14) * 0.35
      : st === "CATCHING"
      ? -0.75
      : st === "PANIC"
      ? -0.6 + Math.sin(t * 24) * 0.5
      : Math.sin(t * 2.5) * 0.08;

  // Left arm
  ctx.save();
  ctx.translate(cx - 16, cy + 10);
  ctx.rotate(0.35 - armWave * 0.7);
  ctx.fillStyle = "#f8fafc";
  ctx.beginPath();
  ctx.roundRect(-4, 0, 7, 16, 3.5);
  ctx.fill();
  ctx.fillStyle = skinColor;
  ctx.beginPath();
  ctx.arc(-0.5, 17, 3.5, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();

  // Right arm
  ctx.save();
  ctx.translate(cx + 16, cy + 10);
  ctx.rotate(-0.35 + armWave);
  ctx.fillStyle = "#f8fafc";
  ctx.beginPath();
  ctx.roundRect(-3, 0, 7, 16, 3.5);
  ctx.fill();
  ctx.fillStyle = skinColor;
  ctx.beginPath();
  ctx.arc(0.5, 17, 3.5, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();

  // 4. Sailor Uniform Torso & Pleated Skirt
  // White blouse
  ctx.fillStyle = "#f8fafc";
  ctx.beginPath();
  ctx.roundRect(cx - 16, cy + 6, 32, 22, 6);
  ctx.fill();

  // Sailor collar
  ctx.fillStyle = uniformNavy;
  ctx.beginPath();
  ctx.moveTo(cx - 16, cy + 6);
  ctx.lineTo(cx + 16, cy + 6);
  ctx.lineTo(cx + 11, cy + 20);
  ctx.lineTo(cx, cy + 15);
  ctx.lineTo(cx - 11, cy + 20);
  ctx.closePath();
  ctx.fill();

  // White collar stripe
  ctx.strokeStyle = "rgba(248, 250, 252, 0.85)";
  ctx.lineWidth = 1.2;
  ctx.beginPath();
  ctx.moveTo(cx - 13, cy + 8);
  ctx.lineTo(cx - 9.5, cy + 17.5);
  ctx.moveTo(cx + 13, cy + 8);
  ctx.lineTo(cx + 9.5, cy + 17.5);
  ctx.stroke();

  // Red sailor ribbon bow
  ctx.fillStyle = ribbonColor;
  ctx.beginPath();
  ctx.moveTo(cx, cy + 15);
  ctx.lineTo(cx - 7, cy + 12);
  ctx.lineTo(cx - 6, cy + 19);
  ctx.closePath();
  ctx.moveTo(cx, cy + 15);
  ctx.lineTo(cx + 7, cy + 12);
  ctx.lineTo(cx + 6, cy + 19);
  ctx.closePath();
  ctx.fill();
  // Ribbon tails
  ctx.beginPath();
  ctx.moveTo(cx - 1, cy + 16);
  ctx.lineTo(cx - 4, cy + 25);
  ctx.lineTo(cx - 0.5, cy + 24);
  ctx.moveTo(cx + 1, cy + 16);
  ctx.lineTo(cx + 4, cy + 25);
  ctx.lineTo(cx + 0.5, cy + 24);
  ctx.fill();

  // Pleated skirt
  ctx.fillStyle = uniformDark;
  ctx.beginPath();
  ctx.moveTo(cx - 15, cy + 25);
  ctx.lineTo(cx + 15, cy + 25);
  ctx.lineTo(cx + 21, cy + 39);
  ctx.lineTo(cx - 21, cy + 39);
  ctx.closePath();
  ctx.fill();

  // Skirt pleats
  ctx.strokeStyle = "rgba(148, 163, 184, 0.25)";
  ctx.lineWidth = 1;
  for (let p = -10; p <= 10; p += 5) {
    ctx.beginPath();
    ctx.moveTo(cx + p, cy + 26);
    ctx.lineTo(cx + p * 1.3, cy + 38.5);
    ctx.stroke();
  }

  // 5. Neck & Chibi Head
  ctx.fillStyle = skinShadow;
  ctx.fillRect(headX - 4, headY + 18, 8, 7);

  ctx.fillStyle = skinColor;
  ctx.beginPath();
  ctx.ellipse(headX, headY, 22, 20, 0, 0, Math.PI * 2);
  ctx.fill();

  // Blush
  if (!isPaused) {
    ctx.fillStyle =
      st === "EATING_TOKENS" || st === "CELEBRATE"
        ? "rgba(244, 114, 182, 0.55)"
        : "rgba(244, 114, 182, 0.35)";
    ctx.beginPath();
    ctx.ellipse(headX - 13, headY + 6, 4.5, 2.4, 0, 0, Math.PI * 2);
    ctx.ellipse(headX + 13, headY + 6, 4.5, 2.4, 0, 0, Math.PI * 2);
    ctx.fill();
  }

  // 6. Anime Eyes
  const blink = Math.sin(t * 1.35) > 0.96 || sleepy || isPaused;
  const eyeY = headY + 1;

  if (st === "PANIC") {
    // Dizzy >< eyes
    ctx.strokeStyle = "#1e293b";
    ctx.lineWidth = 2;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.moveTo(headX - 13, eyeY - 3);
    ctx.lineTo(headX - 7, eyeY);
    ctx.lineTo(headX - 13, eyeY + 3);
    ctx.moveTo(headX + 13, eyeY - 3);
    ctx.lineTo(headX + 7, eyeY);
    ctx.lineTo(headX + 13, eyeY + 3);
    ctx.stroke();
  } else if (st === "CELEBRATE" || st === "EATING_TOKENS") {
    // Happy ^ ^ eyes
    ctx.strokeStyle = "#1e293b";
    ctx.lineWidth = 2.2;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.arc(headX - 10, eyeY + 2, 4.5, Math.PI * 1.15, Math.PI * 1.85);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(headX + 10, eyeY + 2, 4.5, Math.PI * 1.15, Math.PI * 1.85);
    ctx.stroke();
  } else if (blink) {
    ctx.strokeStyle = "#1e293b";
    ctx.lineWidth = 2;
    ctx.lineCap = "round";
    ctx.beginPath();
    ctx.arc(headX - 10, eyeY, 4.5, 0.2, Math.PI - 0.2);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(headX + 10, eyeY, 4.5, 0.2, Math.PI - 0.2);
    ctx.stroke();
  } else {
    // Large anime eyes with iris & catchlight
    for (const side of [-1, 1]) {
      const ex = headX + side * 10;
      ctx.fillStyle = "#1e1b4b";
      ctx.beginPath();
      ctx.ellipse(ex, eyeY, 4.4, st === "CATCHING" ? 5.8 : 5.2, 0, 0, Math.PI * 2);
      ctx.fill();

      // Iris accent
      ctx.fillStyle = st === "CATCHING" ? "#38bdf8" : "#6366f1";
      ctx.beginPath();
      ctx.ellipse(ex, eyeY + 1.2, 3.1, 3.2, 0, 0, Math.PI * 2);
      ctx.fill();

      // White sparkle catchlight
      ctx.fillStyle = "#ffffff";
      ctx.beginPath();
      ctx.arc(ex - 1.3, eyeY - 1.8, 1.5, 0, Math.PI * 2);
      ctx.arc(ex + 1.3, eyeY + 1.6, 0.8, 0, Math.PI * 2);
      ctx.fill();
    }
  }

  // 7. Mouth
  ctx.strokeStyle = "#be123c";
  ctx.lineWidth = 1.6;
  ctx.lineCap = "round";
  ctx.beginPath();
  if (st === "EATING_TOKENS") {
    const open = 2 + Math.abs(Math.sin(t * 16)) * 3;
    ctx.fillStyle = "#fb7185";
    ctx.ellipse(headX, headY + 10, 3.5, open, 0, 0, Math.PI * 2);
    ctx.fill();
  } else if (st === "PANIC") {
    ctx.arc(headX, headY + 13, 4, Math.PI * 1.15, Math.PI * 1.85);
    ctx.stroke();
  } else if (st === "CELEBRATE") {
    ctx.fillStyle = "#fb7185";
    ctx.arc(headX, headY + 9, 4.2, 0, Math.PI);
    ctx.fill();
  } else {
    ctx.arc(headX, headY + 9, 3, 0.15, Math.PI - 0.15);
    ctx.stroke();
  }

  // 8. Front Hair Bangs & Side Locks
  ctx.fillStyle = hairMain;
  // Top crown of hair
  ctx.beginPath();
  ctx.ellipse(headX, headY - 11, 23, 13, 0, Math.PI, Math.PI * 2);
  ctx.fill();

  // Bangs
  ctx.beginPath();
  ctx.moveTo(headX - 22, headY - 10);
  ctx.lineTo(headX - 15, headY - 1);
  ctx.lineTo(headX - 9, headY - 8);
  ctx.lineTo(headX - 2, headY);
  ctx.lineTo(headX + 4, headY - 8);
  ctx.lineTo(headX + 12, headY - 1);
  ctx.lineTo(headX + 18, headY - 9);
  ctx.lineTo(headX + 22, headY - 10);
  ctx.lineTo(headX + 20, headY - 19);
  ctx.lineTo(headX - 20, headY - 19);
  ctx.closePath();
  ctx.fill();

  // Side hair locks framing cheeks
  ctx.beginPath();
  ctx.moveTo(headX - 22, headY - 10);
  ctx.quadraticCurveTo(headX - 25, headY + 8, headX - 18, headY + 20);
  ctx.quadraticCurveTo(headX - 16, headY + 6, headX - 18, headY - 8);
  ctx.closePath();
  ctx.fill();

  ctx.beginPath();
  ctx.moveTo(headX + 22, headY - 10);
  ctx.quadraticCurveTo(headX + 25, headY + 8, headX + 18, headY + 20);
  ctx.quadraticCurveTo(headX + 16, headY + 6, headX + 18, headY - 8);
  ctx.closePath();
  ctx.fill();

  // Hair shine arc
  ctx.strokeStyle = hairHighlight;
  ctx.lineWidth = 2;
  ctx.globalAlpha = 0.65;
  ctx.beginPath();
  ctx.arc(headX, headY - 11, 14, Math.PI * 1.15, Math.PI * 1.85);
  ctx.stroke();
  ctx.globalAlpha = 1;

  // Anime sweat drop on PANIC
  if (st === "PANIC") {
    ctx.fillStyle = "#38bdf8";
    ctx.beginPath();
    ctx.moveTo(headX + 16, headY - 12);
    ctx.quadraticCurveTo(headX + 20, headY - 5, headX + 16, headY - 4);
    ctx.quadraticCurveTo(headX + 12, headY - 5, headX + 16, headY - 12);
    ctx.fill();
  }

  // 9. Level-based accessories
  if (!isPaused && petLevel >= 3) {
    // Cute hairclip on bangs
    ctx.save();
    ctx.fillStyle = tierColor;
    ctx.shadowColor = tierColor;
    ctx.shadowBlur = 6;
    ctx.beginPath();
    ctx.roundRect(headX + 8, headY - 13, 8, 3, 1.5);
    ctx.fill();
    ctx.restore();
  }

  if (!isPaused && petLevel >= 5) {
    // Orbiting sakura petals
    const petalCount = petLevel >= 9 ? 4 : 3;
    for (let i = 0; i < petalCount; i++) {
      const ang = t * 1.8 + (i * Math.PI * 2) / petalCount;
      const px = cx + Math.cos(ang) * 44;
      const py = cy - 4 + Math.sin(ang) * 18;
      ctx.save();
      ctx.translate(px, py);
      ctx.rotate(t * 2 + i);
      ctx.fillStyle = "#fbcfe8";
      ctx.beginPath();
      ctx.ellipse(0, 0, 4, 2.2, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  if (!isPaused && petLevel >= 9) {
    // Mini golden crown
    ctx.save();
    ctx.fillStyle = "#fde047";
    ctx.beginPath();
    ctx.moveTo(headX - 8, headY - 22);
    ctx.lineTo(headX - 10, headY - 30);
    ctx.lineTo(headX - 3, headY - 25);
    ctx.lineTo(headX, headY - 32);
    ctx.lineTo(headX + 3, headY - 25);
    ctx.lineTo(headX + 10, headY - 30);
    ctx.lineTo(headX + 8, headY - 22);
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  }
}

export const JP_SCHOOLGIRL_SKIN: PetSkinDefinition = {
  id: "jp-schoolgirl",
  name: "Sakura-chan",
  subtitle: "Japanese schoolgirl in sailor uniform with sakura accents",
  badge: "Anime",
  render: renderJpSchoolgirl,
};
