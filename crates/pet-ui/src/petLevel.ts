export interface PetLevelTier {
  level: number;
  minXp: number;
  title: string;
  accentColor: string;
}

/**
 * Hardcoded Pet level progression table (1 token = 1 XP).
 * Calibrated for ~100M tokens/day over ~250 working days/year => 25B tokens at Lv.10.
 */
export const PET_LEVEL_TIERS: readonly PetLevelTier[] = [
  { level: 1, minXp: 0, title: "Aether Egg", accentColor: "#a78bfa" },
  { level: 2, minXp: 100_000_000, title: "Token Hatchling", accentColor: "#818cf8" },
  { level: 3, minXp: 500_000_000, title: "Prompt Pixie", accentColor: "#38bdf8" },
  { level: 4, minXp: 1_500_000_000, title: "Context Fox", accentColor: "#2dd4bf" },
  { level: 5, minXp: 3_000_000_000, title: "Stream Guardian", accentColor: "#34d399" },
  { level: 6, minXp: 6_000_000_000, title: "Neural Knight", accentColor: "#fbbf24" },
  { level: 7, minXp: 10_000_000_000, title: "Arcane Sage", accentColor: "#f97316" },
  { level: 8, minXp: 15_000_000_000, title: "Astral Phoenix", accentColor: "#f43f5e" },
  { level: 9, minXp: 20_000_000_000, title: "Celestial Dragon", accentColor: "#e879f9" },
  { level: 10, minXp: 25_000_000_000, title: "Aether Sovereign", accentColor: "#fde047" },
];

export function formatXp(tokens: number): string {
  if (tokens >= 1_000_000_000) {
    return `${(tokens / 1_000_000_000).toFixed(2).replace(/\.?0+$/, "")}B`;
  }
  if (tokens >= 1_000_000) {
    return `${(tokens / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
  }
  if (tokens >= 10_000) {
    return `${(tokens / 1_000).toFixed(1).replace(/\.0$/, "")}K`;
  }
  return tokens.toLocaleString();
}

export interface PetLevelStatus {
  level: number;
  title: string;
  accentColor: string;
  totalXp: number;
  levelMinXp: number;
  nextLevelXp: number | null;
  nextTitle: string | null;
  xpInLevel: number;
  xpNeededForNext: number | null;
  xpRemaining: number;
  progress: number;
  isMaxLevel: boolean;
}

export function computePetLevel(totalTokens: number): PetLevelStatus {
  const totalXp = Math.max(0, Math.floor(totalTokens));

  let tierIdx = 0;
  for (let i = PET_LEVEL_TIERS.length - 1; i >= 0; i--) {
    if (totalXp >= PET_LEVEL_TIERS[i].minXp) {
      tierIdx = i;
      break;
    }
  }

  const current = PET_LEVEL_TIERS[tierIdx];
  const next =
    tierIdx + 1 < PET_LEVEL_TIERS.length ? PET_LEVEL_TIERS[tierIdx + 1] : null;

  if (!next) {
    return {
      level: current.level,
      title: current.title,
      accentColor: current.accentColor,
      totalXp,
      levelMinXp: current.minXp,
      nextLevelXp: null,
      nextTitle: null,
      xpInLevel: totalXp - current.minXp,
      xpNeededForNext: null,
      xpRemaining: 0,
      progress: 100,
      isMaxLevel: true,
    };
  }

  const xpInLevel = totalXp - current.minXp;
  const xpNeededForNext = next.minXp - current.minXp;
  const progress = Math.min(100, Math.max(0, (xpInLevel / xpNeededForNext) * 100));

  return {
    level: current.level,
    title: current.title,
    accentColor: current.accentColor,
    totalXp,
    levelMinXp: current.minXp,
    nextLevelXp: next.minXp,
    nextTitle: next.title,
    xpInLevel,
    xpNeededForNext,
    xpRemaining: Math.max(0, next.minXp - totalXp),
    progress,
    isMaxLevel: false,
  };
}
