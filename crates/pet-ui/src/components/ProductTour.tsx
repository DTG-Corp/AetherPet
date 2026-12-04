import React, { useCallback, useEffect, useState } from "react";
import { ChevronLeft, ChevronRight, Sparkles, X } from "lucide-react";

export type DashboardTab = "observability" | "assistant" | "pet";

interface TourStep {
  tab: DashboardTab;
  target: string;
  badge: string;
  title: string;
  description: string;
  tip: string;
}

const TOUR_STEPS: TourStep[] = [
  {
    tab: "observability",
    target: "pet-level",
    badge: "Step 1 / 6 · Level & XP",
    title: "Welcome to AetherPet!",
    description:
      "Your Pet's Level & XP bar stays pinned at the top. Every AI token you use (1 token = 1 XP) levels up your Pet from Lv.1 to Lv.10 and unlocks visual evolutions.",
    tip: "Double-click the Pet on your desktop anytime to open this Dashboard.",
  },
  {
    tab: "observability",
    target: "llm-kpis",
    badge: "Step 2 / 6 · LLM Observability",
    title: "Track Tokens, Speed & Cost",
    description:
      "These KPI cards and charts automatically capture LLM calls from Antigravity CLI, Cursor IDE, Grok Bot, Ollama, and OpenAI/Anthropic/Gemini without touching agent code.",
    tip: "Filter by Agent or Provider and click any call to inspect its Prompt & Response.",
  },
  {
    tab: "assistant",
    target: "assistant-watchers",
    badge: "Step 3 / 6 · Compliant Watchers",
    title: "Monitor Zalo, Telegram, WhatsApp & Outlook",
    description:
      "AetherPet reads macOS Notification Center (Read-Only) and uses native Rust AXUIElement to watch Chrome, Safari, Edge, and Outlook window titles for unread badges or keywords like Apply and Deadline.",
    tip: "Grant Accessibility permission in System Settings to enable Outlook/Browser tab monitoring.",
  },
  {
    tab: "assistant",
    target: "assistant-rules",
    badge: "Step 4 / 6 · No-AI vs Use-AI",
    title: "Full Control Over AI Usage",
    description:
      "Private 1-on-1 messages default to No-AI — handled strictly by your local rules and custom templates for maximum privacy. Group chats can use local Ollama AI to summarize noisy threads.",
    tip: "Use the 3 Starter Presets above (Balanced, 100% No-AI, Outlook & Apply) for 1-click setup.",
  },
  {
    tab: "assistant",
    target: "assistant-test",
    badge: "Step 5 / 6 · Try It Live",
    title: "Test Interactive Reminder Bubbles",
    description:
      "Pick an app (Zalo, Telegram, Chrome...) and click \"Send Test to Pet\". Your Pet will pop a floating speech bubble with Replied and 15m later (Snooze) actions.",
    tip: "Sample conversations are pre-seeded in the Tracked Messages list below.",
  },
  {
    tab: "pet",
    target: "pet-skins",
    badge: "Step 6 / 6 · Pet Settings",
    title: "Customize Pet Appearance & States",
    description:
      "Switch your desktop Pet's character skin anytime and preview Idle, Eating, Happy, and Panic animations in real time.",
    tip: "Reopen this Product Tour anytime using the Tour button in the top-right header.",
  },
];

interface TargetRect {
  top: number;
  left: number;
  width: number;
  height: number;
}

interface ProductTourProps {
  open: boolean;
  onClose: () => void;
  onSwitchTab: (tab: DashboardTab) => void;
}

export const ProductTour: React.FC<ProductTourProps> = ({
  open,
  onClose,
  onSwitchTab,
}) => {
  const [stepIdx, setStepIdx] = useState(0);
  const [rect, setRect] = useState<TargetRect | null>(null);

  const step = TOUR_STEPS[stepIdx];

  const measureTarget = useCallback((targetId: string, shouldScroll: boolean) => {
    const el = document.querySelector(`[data-tour="${targetId}"]`) as HTMLElement | null;
    if (!el) {
      setRect(null);
      return;
    }
    if (shouldScroll) {
      el.scrollIntoView({ behavior: "smooth", block: "center" });
    }
    const r = el.getBoundingClientRect();
    setRect({
      top: r.top,
      left: r.left,
      width: r.width,
      height: r.height,
    });
  }, []);

  useEffect(() => {
    if (!open) return;
    setStepIdx(0);
    onSwitchTab(TOUR_STEPS[0].tab);
  }, [open, onSwitchTab]);

  useEffect(() => {
    if (!open) return;
    const t1 = window.setTimeout(() => measureTarget(step.target, true), 60);
    const t2 = window.setTimeout(() => measureTarget(step.target, false), 320);

    const onUpdate = () => measureTarget(step.target, false);
    window.addEventListener("resize", onUpdate);
    window.addEventListener("scroll", onUpdate, true);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
      window.removeEventListener("resize", onUpdate);
      window.removeEventListener("scroll", onUpdate, true);
    };
  }, [open, step.target, measureTarget]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const isFirst = stepIdx === 0;
  const isLast = stepIdx === TOUR_STEPS.length - 1;

  const goTo = (nextIdx: number) => {
    setStepIdx(nextIdx);
    onSwitchTab(TOUR_STEPS[nextIdx].tab);
  };

  // Compute anchored card position near the spotlighted element
  const vw = typeof window !== "undefined" ? window.innerWidth : 900;
  const vh = typeof window !== "undefined" ? window.innerHeight : 640;
  const cardWidth = Math.min(440, vw - 24);
  const cardEstHeight = 220;

  let cardStyle: React.CSSProperties;
  if (rect) {
    const spaceBelow = vh - (rect.top + rect.height);
    const placeBelow = spaceBelow >= cardEstHeight + 16 || rect.top < cardEstHeight + 16;
    const rawTop = placeBelow
      ? Math.min(vh - cardEstHeight - 12, rect.top + rect.height + 10)
      : Math.max(12, rect.top - cardEstHeight - 10);
    const rawLeft = Math.max(
      12,
      Math.min(vw - cardWidth - 12, rect.left + rect.width / 2 - cardWidth / 2)
    );
    cardStyle = {
      position: "fixed",
      top: rawTop,
      left: rawLeft,
      width: cardWidth,
    };
  } else {
    cardStyle = {
      position: "fixed",
      bottom: 24,
      left: Math.max(12, (vw - cardWidth) / 2),
      width: cardWidth,
    };
  }

  return (
    <div className="tour-overlay" role="dialog" aria-modal="true">
      {rect ? (
        <div
          className="tour-spotlight"
          style={{
            top: Math.max(4, rect.top - 4),
            left: Math.max(4, rect.left - 4),
            width: rect.width + 8,
            height: rect.height + 8,
          }}
        />
      ) : (
        <div className="tour-dim-fallback" />
      )}

      <div className="tour-card" style={cardStyle}>
        <div className="tour-head">
          <span className="tour-badge">
            <Sparkles size={12} />
            {step.badge}
          </span>
          <button
            type="button"
            className="btn-mini"
            onClick={onClose}
            title="Close tour"
          >
            <X size={13} />
          </button>
        </div>

        <div className="tour-title">{step.title}</div>
        <div className="tour-desc">{step.description}</div>
        <div className="tour-tip">
          <strong>Tip:</strong> {step.tip}
        </div>

        <div className="tour-footer">
          <div className="tour-dots">
            {TOUR_STEPS.map((_, idx) => (
              <button
                key={idx}
                type="button"
                className={`tour-dot ${idx === stepIdx ? "active" : ""}`}
                onClick={() => goTo(idx)}
                aria-label={`Step ${idx + 1}`}
              />
            ))}
          </div>

          <div className="tour-actions">
            <button type="button" className="btn-pill" onClick={onClose}>
              Skip
            </button>
            {!isFirst && (
              <button
                type="button"
                className="btn-pill"
                onClick={() => goTo(stepIdx - 1)}
              >
                <ChevronLeft size={13} />
                Back
              </button>
            )}
            <button
              type="button"
              className="btn-pill resume"
              onClick={() => (isLast ? onClose() : goTo(stepIdx + 1))}
            >
              {isLast ? "Done" : "Next"}
              {!isLast && <ChevronRight size={13} />}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
