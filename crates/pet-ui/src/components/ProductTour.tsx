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
    badge: "Bước 1 / 6 · Level & XP",
    title: "Chào mừng đến với AetherPet!",
    description:
      "Thanh Level & XP này luôn hiển thị phía trên. Mỗi token bạn dùng với AI (1 token = 1 XP) giúp Pet tiến hóa từ Lv.1 đến Lv.10 và mở khóa hiệu ứng mới.",
    tip: "Double-click vào Pet trên màn hình bất cứ lúc nào để mở nhanh Dashboard này.",
  },
  {
    tab: "observability",
    target: "llm-kpis",
    badge: "Bước 2 / 6 · LLM Observability",
    title: "Theo dõi Token, Tốc độ & Chi phí AI",
    description:
      "Khu vực KPI và biểu đồ bên dưới tự động ghi nhận mọi cuộc gọi AI từ Antigravity CLI, Cursor IDE, Grok Bot, Ollama hoặc OpenAI/Anthropic/Gemini.",
    tip: "Bạn có thể lọc theo Agent hoặc Provider và xem chi tiết Prompt/Response.",
  },
  {
    tab: "assistant",
    target: "assistant-watchers",
    badge: "Bước 3 / 6 · Watchers hợp pháp",
    title: "Theo dõi Zalo, Telegram, WhatsApp & Outlook",
    description:
      "AetherPet đọc thông báo hệ thống macOS (Read-Only) và dùng Rust AXUIElement đọc tiêu đề tab Chrome / Safari / Edge / Outlook để bắt thư chưa đọc hoặc từ khóa Apply, Deadline.",
    tip: "Cấp quyền Accessibility (Trợ năng) trong System Settings nếu bạn muốn theo dõi tab Outlook/trình duyệt.",
  },
  {
    tab: "assistant",
    target: "assistant-rules",
    badge: "Bước 4 / 6 · Pattern No-AI / AI",
    title: "Toàn quyền chọn Không dùng AI vs Dùng AI",
    description:
      "Tin nhắn riêng tư (1-1) mặc định KHÔNG dùng AI — App tự nhắc theo câu mẫu của bạn để bảo mật tuyệt đối. Tin nhắn hội nhóm có thể chọn Dùng AI (Ollama local) để tóm tắt.",
    tip: "Bạn có thể dùng 3 Mẫu cài đặt nhanh ở trên (Cân bằng, 100% No-AI, Outlook & Apply).",
  },
  {
    tab: "assistant",
    target: "assistant-test",
    badge: "Bước 5 / 6 · Thử nghiệm ngay",
    title: "Test bong bóng nhắc nhở tương tác",
    description:
      "Chọn ứng dụng (Zalo, Telegram, Chrome...) rồi bấm \"Gửi test lên Pet\". Pet sẽ nổi bong bóng chat ngay trên màn hình với nút Đã rep và 15p nữa (Snooze).",
    tip: "Dữ liệu mẫu ban đầu đã được seed sẵn trong danh sách bên dưới để bạn làm quen.",
  },
  {
    tab: "pet",
    target: "pet-skins",
    badge: "Bước 6 / 6 · Cài đặt Pet",
    title: "Chọn ngoại hình (Skin) & Trạng thái Pet",
    description:
      "Tại đây bạn có thể đổi nhân vật hiển thị trên desktop (Skin) và xem trước các trạng thái Idle, Eating, Happy, Panic theo thời gian thực.",
    tip: "Bạn có thể mở lại hướng dẫn này bất cứ lúc nào bằng nút Hướng dẫn ở góc trên phải.",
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
            title="Đóng hướng dẫn"
          >
            <X size={13} />
          </button>
        </div>

        <div className="tour-title">{step.title}</div>
        <div className="tour-desc">{step.description}</div>
        <div className="tour-tip">
          <strong>Mẹo:</strong> {step.tip}
        </div>

        <div className="tour-footer">
          <div className="tour-dots">
            {TOUR_STEPS.map((_, idx) => (
              <button
                key={idx}
                type="button"
                className={`tour-dot ${idx === stepIdx ? "active" : ""}`}
                onClick={() => goTo(idx)}
                aria-label={`Bước ${idx + 1}`}
              />
            ))}
          </div>

          <div className="tour-actions">
            <button type="button" className="btn-pill" onClick={onClose}>
              Bỏ qua
            </button>
            {!isFirst && (
              <button
                type="button"
                className="btn-pill"
                onClick={() => goTo(stepIdx - 1)}
              >
                <ChevronLeft size={13} />
                Quay lại
              </button>
            )}
            <button
              type="button"
              className="btn-pill resume"
              onClick={() => (isLast ? onClose() : goTo(stepIdx + 1))}
            >
              {isLast ? "Hoàn tất" : "Tiếp theo"}
              {!isLast && <ChevronRight size={13} />}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
