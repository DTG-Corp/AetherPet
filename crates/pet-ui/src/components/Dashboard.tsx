import React, { useCallback, useMemo, useState } from "react";
import { HelpCircle, Pause, Play, Power, RefreshCw, ShieldOff } from "lucide-react";
import {
  LlmCallRecord,
  PeriodCostSummary,
  PetAnimationState,
  ProcessCostSummary,
  ProviderCostSummary,
} from "../types";
import { formatXp, PetLevelStatus } from "../petLevel";
import { PET_SKINS } from "../skins/registry";
import { PetSkinId } from "../skins/types";
import { PetCanvas } from "./PetCanvas";
import { AssistantPanel } from "./AssistantPanel";
import { DashboardTab, ProductTour } from "./ProductTour";

interface DashboardProps {
  calls: LlmCallRecord[];
  processStats: ProcessCostSummary[];
  providerStats: ProviderCostSummary[];
  dayStats: PeriodCostSummary[];
  weekStats: PeriodCostSummary[];
  monthStats: PeriodCostSummary[];
  paused: boolean;
  collectorMode: string;
  sessionCostUsd: number;
  sessionTokens: number;
  petLevel: PetLevelStatus;
  skinId: PetSkinId;
  onChangeSkin: (skinId: PetSkinId) => void;
  connected: boolean;
  onTogglePause: () => void;
  onCleanupCa: () => void;
  onRefresh: () => void;
  onQuitApp?: () => void;
}

type Granularity = "day" | "week" | "month";

export const Dashboard: React.FC<DashboardProps> = ({
  calls,
  processStats,
  providerStats,
  dayStats,
  weekStats,
  monthStats,
  paused,
  collectorMode,
  sessionCostUsd,
  sessionTokens,
  petLevel,
  skinId,
  onChangeSkin,
  connected,
  onTogglePause,
  onCleanupCa,
  onRefresh,
  onQuitApp,
}) => {
  const [selectedCall, setSelectedCall] = useState<number | null>(null);
  const [granularity, setGranularity] = useState<Granularity>("day");
  const [agentFilter, setAgentFilter] = useState<string>("ALL");
  const [providerFilter, setProviderFilter] = useState<string>("ALL");
  const [previewState, setPreviewState] = useState<PetAnimationState>("IDLE");
  const [activeTab, setActiveTab] = useState<DashboardTab>("observability");
  const [tourOpen, setTourOpen] = useState<boolean>(() => {
    try {
      return localStorage.getItem("aetherpet_tour_done_v1") !== "1";
    } catch {
      return false;
    }
  });

  const handleCloseTour = useCallback(() => {
    setTourOpen(false);
    try {
      localStorage.setItem("aetherpet_tour_done_v1", "1");
    } catch {
      // Ignore storage errors
    }
  }, []);

  const todaySummary = dayStats[0];
  const weekSummary = weekStats[0];
  const monthSummary = monthStats[0];

  const activePeriodStats =
    granularity === "day"
      ? dayStats
      : granularity === "week"
      ? weekStats
      : monthStats;

  const maxPeriodTokens = Math.max(
    1,
    ...activePeriodStats.map(
      (p) => p.total_prompt_tokens + p.total_completion_tokens
    )
  );
  const maxAgentTokens = Math.max(
    1,
    ...processStats.map(
      (p) => p.total_prompt_tokens + p.total_completion_tokens
    )
  );
  const maxProviderTokens = Math.max(
    1,
    ...providerStats.map(
      (p) => p.total_prompt_tokens + p.total_completion_tokens
    )
  );

  const filteredCalls = useMemo(() => {
    return calls.filter((c) => {
      if (agentFilter !== "ALL" && c.process_name !== agentFilter) return false;
      if (providerFilter !== "ALL" && c.provider !== providerFilter)
        return false;
      return true;
    });
  }, [calls, agentFilter, providerFilter]);

  const formatTok = (inTok: number, outTok: number) =>
    (inTok + outTok).toLocaleString();

  return (
    <div className="dashboard-window">
      <div className="dash-header">
        <div>
          <div className="dash-title">AetherPet Observability Dashboard</div>
          <div className="dash-sub">
            <span className={`dot ${connected ? "online" : "offline"}`} />
            {connected ? `Daemon (${collectorMode})` : "Offline / Demo"} · Phiên
            hiện tại: {sessionTokens.toLocaleString()} tok · $
            {sessionCostUsd.toFixed(4)}
          </div>
        </div>
        <div className="dash-actions">
          <button
            className="btn-pill"
            onClick={() => setTourOpen(true)}
            title="Mở Product Tour hướng dẫn sử dụng"
          >
            <HelpCircle size={12} />
            Hướng dẫn
          </button>
          <button className="btn-icon" onClick={onRefresh} title="Refresh Data">
            <RefreshCw size={14} />
          </button>
          <button
            className={`btn-pill ${paused ? "resume" : "pause"}`}
            onClick={onTogglePause}
          >
            {paused ? <Play size={12} /> : <Pause size={12} />}
            {paused ? "Resume" : "Pause"}
          </button>
          <button
            className="btn-icon danger"
            onClick={onCleanupCa}
            title="Uninstall Local Root CA"
          >
            <ShieldOff size={14} />
          </button>
          {onQuitApp && (
            <button
              className="btn-icon danger"
              onClick={onQuitApp}
              title="Exit AetherPet & Disable Proxy"
            >
              <Power size={14} />
            </button>
          )}
        </div>
      </div>

      {/* Pet Level & XP Banner */}
      <div className="pet-level-banner" data-tour="pet-level">
        <div className="pet-level-left">
          <span
            className="pet-level-badge"
            style={{
              borderColor: petLevel.accentColor,
              color: petLevel.accentColor,
            }}
          >
            Lv.{petLevel.level}
          </span>
          <div>
            <div className="pet-level-title">{petLevel.title}</div>
            <div className="pet-level-xp-text" title={`${petLevel.totalXp.toLocaleString()} tok`}>
              Tổng XP: {formatXp(petLevel.totalXp)} tok
              {!petLevel.isMaxLevel && petLevel.nextTitle
                ? ` · Tiếp theo: Lv.${petLevel.level + 1} (${petLevel.nextTitle})`
                : " · Cấp tối đa!"}
            </div>
          </div>
        </div>
        <div className="pet-level-right">
          <div className="pet-level-progress-meta">
            <span>
              {petLevel.isMaxLevel
                ? "MAX LEVEL"
                : `${formatXp(petLevel.xpInLevel)} / ${formatXp(petLevel.xpNeededForNext ?? 0)} XP`}
            </span>
            <span>
              {petLevel.isMaxLevel
                ? "100%"
                : `Còn ${formatXp(petLevel.xpRemaining)} tok`}
            </span>
          </div>
          <div className="pet-level-bar-track">
            <div
              className="pet-level-bar-fill"
              style={{
                width: `${Math.max(2, petLevel.progress)}%`,
                background: `linear-gradient(90deg, #8b5cf6, ${petLevel.accentColor})`,
              }}
            />
          </div>
        </div>
      </div>

      <div className="dash-nav-bar">
        <div className="seg-tabs dash-nav-tabs">
          <button
            type="button"
            className={`seg-btn ${activeTab === "observability" ? "active" : ""}`}
            onClick={() => setActiveTab("observability")}
          >
            LLM Observability
          </button>
          <button
            type="button"
            className={`seg-btn ${activeTab === "assistant" ? "active" : ""}`}
            onClick={() => setActiveTab("assistant")}
          >
            Trợ lý &amp; Nhắc nhở
          </button>
          <button
            type="button"
            className={`seg-btn ${activeTab === "pet" ? "active" : ""}`}
            onClick={() => setActiveTab("pet")}
          >
            Cài đặt Pet
          </button>
        </div>
      </div>

      <div className="dash-body">
      {activeTab === "assistant" ? (
        <AssistantPanel />
      ) : activeTab === "pet" ? (
        <>

      {/* Pet Appearance / Skin Picker */}
      <div className="skin-picker-section" data-tour="pet-skins">
        <div className="skin-picker-header">
          <div>
            <div className="skin-picker-title">Ngoại hình Pet</div>
            <div className="skin-picker-sub">
              Chọn nhân vật hiển thị trên desktop · đồng bộ tức thì
            </div>
          </div>
          <div className="seg-group">
            {(
              [
                { id: "IDLE", label: "Idle" },
                { id: "EATING_TOKENS", label: "Eating" },
                { id: "CELEBRATE", label: "Happy" },
                { id: "PANIC", label: "Panic" },
              ] as const
            ).map((opt) => (
              <button
                key={opt.id}
                className={`seg-btn ${previewState === opt.id ? "active" : ""}`}
                onClick={() => setPreviewState(opt.id)}
              >
                {opt.label}
              </button>
            ))}
          </div>
        </div>
        <div className="skin-grid">
          {PET_SKINS.map((skin) => {
            const active = skin.id === skinId;
            return (
              <button
                key={skin.id}
                type="button"
                className={`skin-card ${active ? "active" : ""}`}
                onClick={() => onChangeSkin(skin.id)}
              >
                <div className="skin-preview-box">
                  <PetCanvas
                    state={previewState}
                    tps={previewState === "EATING_TOKENS" ? 65 : 0}
                    isSleeping={false}
                    paused={paused}
                    level={petLevel.level}
                    accentColor={petLevel.accentColor}
                    skinId={skin.id}
                    size={88}
                  />
                </div>
                <div className="skin-info">
                  <div className="skin-name-row">
                    <span className="skin-name">{skin.name}</span>
                    <span className="skin-badge">{skin.badge}</span>
                  </div>
                  <div className="skin-desc">{skin.subtitle}</div>
                </div>
              </button>
            );
          })}
        </div>
      </div>
        </>
      ) : (
        <>
      {/* KPI Cards: Today / Week / Month */}
      <div className="kpi-grid" data-tour="llm-kpis">
        <div className="kpi-card">
          <div className="kpi-label">Hôm nay ({todaySummary?.period ?? "—"})</div>
          <div className="kpi-value">
            {todaySummary
              ? formatTok(
                  todaySummary.total_prompt_tokens,
                  todaySummary.total_completion_tokens
                )
              : "0"}{" "}
            <span>tok</span>
          </div>
          <div className="kpi-sub">
            {todaySummary?.request_count ?? 0} calls · $
            {(todaySummary?.total_cost_usd ?? 0).toFixed(4)}
          </div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Tuần này ({weekSummary?.period ?? "—"})</div>
          <div className="kpi-value">
            {weekSummary
              ? formatTok(
                  weekSummary.total_prompt_tokens,
                  weekSummary.total_completion_tokens
                )
              : "0"}{" "}
            <span>tok</span>
          </div>
          <div className="kpi-sub">
            {weekSummary?.request_count ?? 0} calls · $
            {(weekSummary?.total_cost_usd ?? 0).toFixed(4)}
          </div>
        </div>
        <div className="kpi-card">
          <div className="kpi-label">Tháng này ({monthSummary?.period ?? "—"})</div>
          <div className="kpi-value">
            {monthSummary
              ? formatTok(
                  monthSummary.total_prompt_tokens,
                  monthSummary.total_completion_tokens
                )
              : "0"}{" "}
            <span>tok</span>
          </div>
          <div className="kpi-sub">
            {monthSummary?.request_count ?? 0} calls · $
            {(monthSummary?.total_cost_usd ?? 0).toFixed(4)}
          </div>
        </div>
      </div>

      {/* Breakdown Grid: By Agent, By Provider, By Period */}
      <div className="analytics-grid">
        <div className="analytics-card">
          <div className="section-label">Theo Agent (Process)</div>
          {processStats.length === 0 ? (
            <div className="empty-state">Chưa có dữ liệu Agent.</div>
          ) : (
            <div className="process-bars">
              {processStats.map((p) => {
                const tok = p.total_prompt_tokens + p.total_completion_tokens;
                return (
                  <div key={p.process_name} className="bar-row">
                    <span className="bar-name" title={p.process_name}>
                      {p.process_name}
                    </span>
                    <div className="bar-track">
                      <div
                        className="bar-fill"
                        style={{
                          width: `${Math.max(6, (tok / maxAgentTokens) * 100)}%`,
                        }}
                      />
                    </div>
                    <span className="bar-val">
                      {tok.toLocaleString()} tok · ${p.total_cost_usd.toFixed(3)}
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="analytics-card">
          <div className="section-label">Theo Provider</div>
          {providerStats.length === 0 ? (
            <div className="empty-state">Chưa có dữ liệu Provider.</div>
          ) : (
            <div className="process-bars">
              {providerStats.map((p) => {
                const tok = p.total_prompt_tokens + p.total_completion_tokens;
                return (
                  <div key={p.provider} className="bar-row">
                    <span className="bar-name">{p.provider}</span>
                    <div className="bar-track">
                      <div
                        className="bar-fill provider-fill"
                        style={{
                          width: `${Math.max(
                            6,
                            (tok / maxProviderTokens) * 100
                          )}%`,
                        }}
                      />
                    </div>
                    <span className="bar-val">
                      {tok.toLocaleString()} tok · ${p.total_cost_usd.toFixed(3)}
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="analytics-card">
          <div className="section-header-row">
            <div className="section-label">Tổng kết theo thời gian</div>
            <div className="seg-tabs">
              {(["day", "week", "month"] as Granularity[]).map((g) => (
                <button
                  key={g}
                  className={`seg-btn ${granularity === g ? "active" : ""}`}
                  onClick={() => setGranularity(g)}
                >
                  {g === "day" ? "Ngày" : g === "week" ? "Tuần" : "Tháng"}
                </button>
              ))}
            </div>
          </div>
          {activePeriodStats.length === 0 ? (
            <div className="empty-state">Chưa có lịch sử.</div>
          ) : (
            <div className="process-bars">
              {activePeriodStats.slice(0, 8).map((p) => {
                const tok = p.total_prompt_tokens + p.total_completion_tokens;
                return (
                  <div key={p.period} className="bar-row">
                    <span className="bar-name">{p.period}</span>
                    <div className="bar-track">
                      <div
                        className="bar-fill period-fill"
                        style={{
                          width: `${Math.max(6, (tok / maxPeriodTokens) * 100)}%`,
                        }}
                      />
                    </div>
                    <span className="bar-val">
                      {tok.toLocaleString()} tok · ${p.total_cost_usd.toFixed(3)}
                    </span>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {/* History Section */}
      <div className="dash-section calls-section">
        <div className="section-header-row">
          <div className="section-label">
            Lịch sử gọi LLM ({filteredCalls.length})
          </div>
          <div className="filter-row">
            <select
              className="filter-select"
              value={agentFilter}
              onChange={(e) => setAgentFilter(e.target.value)}
            >
              <option value="ALL">Tất cả Agent</option>
              {processStats.map((p) => (
                <option key={p.process_name} value={p.process_name}>
                  {p.process_name}
                </option>
              ))}
            </select>
            <select
              className="filter-select"
              value={providerFilter}
              onChange={(e) => setProviderFilter(e.target.value)}
            >
              <option value="ALL">Tất cả Provider</option>
              {providerStats.map((p) => (
                <option key={p.provider} value={p.provider}>
                  {p.provider}
                </option>
              ))}
            </select>
          </div>
        </div>
        <div className="calls-list">
          {filteredCalls.length === 0 ? (
            <div className="empty-state">
              Chưa có cuộc gọi nào khớp bộ lọc (hoặc bấm ✨ để giả lập).
            </div>
          ) : (
            filteredCalls.map((c, idx) => {
              const rowKey = c.id ?? c.connection_id * 1000 + idx;
              return (
                <div
                  key={rowKey}
                  className={`call-item ${
                    selectedCall === rowKey ? "active" : ""
                  }`}
                  onClick={() =>
                    setSelectedCall(selectedCall === rowKey ? null : rowKey)
                  }
                >
                  <div className="call-top">
                    <span className="badge">{c.provider}</span>
                    <span className="model-name">{c.model}</span>
                    <span className="proc-tag">{c.process_name}</span>
                    <span className="time-tag">
                      {new Date(c.created_at_ms).toLocaleString()}
                    </span>
                    <span className="cost-tag">${c.cost_usd.toFixed(4)}</span>
                  </div>
                  <div className="call-meta">
                    {(c.prompt_tokens + c.completion_tokens).toLocaleString()}{" "}
                    tok ({c.prompt_tokens.toLocaleString()} in /{" "}
                    {c.completion_tokens.toLocaleString()} out) · TTFT{" "}
                    {c.ttft_ms}ms · {c.total_ms}ms
                  </div>
                  {selectedCall === rowKey && (
                    <div className="call-detail">
                      <div>
                        <strong>Prompt:</strong> {c.prompt_preview || "(empty)"}
                      </div>
                      <div>
                        <strong>Response:</strong>{" "}
                        {c.response_preview || "(streaming...)"}
                      </div>
                    </div>
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>
        </>
      )}
      </div>
      <ProductTour
        open={tourOpen}
        onClose={handleCloseTour}
        onSwitchTab={setActiveTab}
      />
    </div>
  );
};
