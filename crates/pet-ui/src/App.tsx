import React, { useCallback, useEffect, useRef, useState } from "react";
import { PetCanvas } from "./components/PetCanvas";
import { Dashboard } from "./components/Dashboard";
import { computePetLevel } from "./petLevel";
import {
  DEFAULT_PET_SKIN_ID,
  isValidPetSkinId,
  PET_SKIN_STORAGE_KEY,
} from "./skins/registry";
import { PetSkinId } from "./skins/types";
import {
  formatProviderName,
  LlmCallRecord,
  PeriodCostSummary,
  PetAnimationState,
  PetEvent,
  ProcessCostSummary,
  ProviderCostSummary,
} from "./types";

function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function isDashboardView(): boolean {
  if (typeof window === "undefined") return false;
  return new URLSearchParams(window.location.search).get("view") === "dashboard";
}

const WS_URL = isTauri()
  ? "ws://127.0.0.1:7878/ws"
  : `ws://${window.location.host}/ws`;
const API_BASE = isTauri() ? "http://127.0.0.1:7878/api" : "/api";

async function tauriInvoke(cmd: string, args?: Record<string, unknown>) {
  if (!isTauri()) return;
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke(cmd, args);
  } catch {
    // Ignore when running outside Tauri
  }
}

export const App: React.FC = () => {
  const dashboardMode = isDashboardView();

  const [petState, setPetState] = useState<PetAnimationState>("IDLE");
  const [tps, setTps] = useState(0);
  const [isSleeping, setIsSleeping] = useState(false);
  const [paused, setPaused] = useState(false);
  const [connected, setConnected] = useState(false);
  const [collectorMode, setCollectorMode] = useState("mitm");
  const [activeBadge, setActiveBadge] = useState<string | null>(null);
  const [bubbleText, setBubbleText] = useState<string | null>(null);
  const [activeReminder, setActiveReminder] = useState<Extract<
    PetEvent,
    { type: "assistant_reminder" }
  > | null>(null);
  const [isHovered, setIsHovered] = useState(false);

  const [calls, setCalls] = useState<LlmCallRecord[]>([]);
  const [processStats, setProcessStats] = useState<ProcessCostSummary[]>([]);
  const [providerStats, setProviderStats] = useState<ProviderCostSummary[]>([]);
  const [dayStats, setDayStats] = useState<PeriodCostSummary[]>([]);
  const [weekStats, setWeekStats] = useState<PeriodCostSummary[]>([]);
  const [monthStats, setMonthStats] = useState<PeriodCostSummary[]>([]);
  const [sessionCostUsd, setSessionCostUsd] = useState(0);
  const [sessionTokens, setSessionTokens] = useState(0);
  const [lifetimeTokens, setLifetimeTokens] = useState<number>(() => {
    try {
      const saved = localStorage.getItem("aetherpet_xp_v1");
      const n = saved ? Number(saved) : 0;
      return Number.isFinite(n) && n > 0 ? n : 0;
    } catch {
      return 0;
    }
  });
  const [justLeveledUp, setJustLeveledUp] = useState(false);
  const [skinId, setSkinId] = useState<PetSkinId>(() => {
    try {
      const saved = localStorage.getItem(PET_SKIN_STORAGE_KEY);
      return isValidPetSkinId(saved) ? saved : DEFAULT_PET_SKIN_ID;
    } catch {
      return DEFAULT_PET_SKIN_ID;
    }
  });

  const handleChangeSkin = useCallback(async (nextSkin: PetSkinId) => {
    setSkinId(nextSkin);
    try {
      localStorage.setItem(PET_SKIN_STORAGE_KEY, nextSkin);
    } catch {
      // Ignore storage errors
    }
    if (isTauri()) {
      try {
        const { emit } = await import("@tauri-apps/api/event");
        await emit("pet-skin-changed", { skinId: nextSkin });
      } catch {
        // Ignore outside Tauri
      }
    }
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    const onStorage = (e: StorageEvent) => {
      if (e.key === PET_SKIN_STORAGE_KEY && isValidPetSkinId(e.newValue)) {
        setSkinId(e.newValue);
      }
    };
    window.addEventListener("storage", onStorage);

    if (isTauri()) {
      (async () => {
        try {
          const { listen } = await import("@tauri-apps/api/event");
          unlisten = await listen<{ skinId?: string }>(
            "pet-skin-changed",
            (event) => {
              const next = event.payload?.skinId;
              if (isValidPetSkinId(next)) {
                setSkinId(next);
              }
            }
          );
        } catch {
          // Ignore
        }
      })();
    }

    return () => {
      window.removeEventListener("storage", onStorage);
      if (unlisten) unlisten();
    };
  }, []);

  const petLevel = computePetLevel(lifetimeTokens);
  const prevLevelRef = useRef<number>(petLevel.level);
  const hasSyncedDaemonRef = useRef<boolean>(false);
  const levelUpTimerRef = useRef<number | null>(null);

  const wsRef = useRef<WebSocket | null>(null);
  const lastActivityRef = useRef<number>(Date.now());
  const idleTimerRef = useRef<number | null>(null);

  useEffect(() => {
    try {
      localStorage.setItem("aetherpet_xp_v1", String(lifetimeTokens));
    } catch {
      // Ignore storage errors
    }
  }, [lifetimeTokens]);

  useEffect(() => {
    if (petLevel.level > prevLevelRef.current) {
      setJustLeveledUp(true);
      setPetState("CELEBRATE");
      setBubbleText(`LEVEL UP! Lv.${petLevel.level} · ${petLevel.title}`);
      if (levelUpTimerRef.current) window.clearTimeout(levelUpTimerRef.current);
      levelUpTimerRef.current = window.setTimeout(() => {
        setJustLeveledUp(false);
        setPetState("IDLE");
        setBubbleText(null);
      }, 4200);
    }
    prevLevelRef.current = petLevel.level;
  }, [petLevel.level, petLevel.title]);

  const refreshHistory = useCallback(async () => {
    try {
      const [statusRes, callsRes, procRes, provRes, dayRes, weekRes, monthRes] =
        await Promise.all([
          fetch(`${API_BASE}/status`),
          dashboardMode ? fetch(`${API_BASE}/calls`) : Promise.resolve(null),
          dashboardMode
            ? fetch(`${API_BASE}/stats/processes`)
            : Promise.resolve(null),
          dashboardMode
            ? fetch(`${API_BASE}/stats/providers`)
            : Promise.resolve(null),
          dashboardMode
            ? fetch(`${API_BASE}/stats/periods?granularity=day`)
            : Promise.resolve(null),
          dashboardMode
            ? fetch(`${API_BASE}/stats/periods?granularity=week`)
            : Promise.resolve(null),
          dashboardMode
            ? fetch(`${API_BASE}/stats/periods?granularity=month`)
            : Promise.resolve(null),
        ]);

      if (statusRes.ok) {
        const st = await statusRes.json();
        setSessionCostUsd(st.session_cost_usd ?? 0);
        setSessionTokens(
          (st.session_prompt_tokens ?? 0) + (st.session_completion_tokens ?? 0)
        );
        if (typeof st.lifetime_tokens === "number") {
          if (!hasSyncedDaemonRef.current) {
            hasSyncedDaemonRef.current = true;
            prevLevelRef.current = computePetLevel(st.lifetime_tokens).level;
          }
          setLifetimeTokens(st.lifetime_tokens);
        }
        setPaused(Boolean(st.paused));
        setCollectorMode(st.collector_mode ?? "mitm");
      }
      if (callsRes && callsRes.ok) setCalls(await callsRes.json());
      if (procRes && procRes.ok) setProcessStats(await procRes.json());
      if (provRes && provRes.ok) setProviderStats(await provRes.json());
      if (dayRes && dayRes.ok) setDayStats(await dayRes.json());
      if (weekRes && weekRes.ok) setWeekStats(await weekRes.json());
      if (monthRes && monthRes.ok) setMonthStats(await monthRes.json());
    } catch {
      // Daemon offline
    }
  }, [dashboardMode]);

  const handleEvent = useCallback(
    (evt: PetEvent) => {
      lastActivityRef.current = Date.now();
      setIsSleeping(false);
      if (idleTimerRef.current) window.clearTimeout(idleTimerRef.current);

      switch (evt.type) {
        case "connection_started": {
          const prov = formatProviderName(evt.provider);
          setPetState("CATCHING");
          setActiveBadge(`${prov} · ${evt.process_name}`);
          setBubbleText(`${evt.model}`);
          break;
        }
        case "token_chunk_received": {
          setPetState("EATING_TOKENS");
          setTps(evt.current_tps);
          setBubbleText(`${evt.current_tps.toFixed(1)} tok/s`);
          break;
        }
        case "request_completed": {
          const totalTok = evt.prompt_tokens + evt.completion_tokens;
          setPetState("CELEBRATE");
          setTps(0);
          setBubbleText(`+${totalTok.toLocaleString()} tok | $${evt.cost_usd.toFixed(4)}`);
          setSessionCostUsd((prev) => prev + evt.cost_usd);
          setSessionTokens((prev) => prev + totalTok);
          setLifetimeTokens((prev) => prev + totalTok);
          idleTimerRef.current = window.setTimeout(() => {
            setPetState("IDLE");
            setActiveBadge(null);
            setBubbleText(null);
          }, 3200);
          refreshHistory();
          break;
        }
        case "alert_triggered": {
          setPetState("PANIC");
          setBubbleText(evt.message);
          idleTimerRef.current = window.setTimeout(() => {
            setPetState("IDLE");
            setBubbleText(null);
          }, 5000);
          break;
        }
        case "status_changed": {
          setPaused(evt.paused);
          setCollectorMode(evt.collector_mode);
          break;
        }
        case "assistant_reminder": {
          setActiveReminder(evt);
          setBubbleText(null);
          setPetState("CELEBRATE");
          idleTimerRef.current = window.setTimeout(() => {
            setPetState("IDLE");
          }, 3000);
          break;
        }
        case "assistant_reminder_acked": {
          setActiveReminder((prev) =>
            prev && prev.reminder_id === evt.reminder_id ? null : prev
          );
          break;
        }
      }
    },
    [refreshHistory]
  );

  const ackActiveReminder = useCallback(
    async (action: "replied" | "snooze" | "dismiss", snoozeMinutes?: number) => {
      if (!activeReminder) return;
      const id = activeReminder.reminder_id;
      setActiveReminder(null);
      try {
        await fetch(`${API_BASE}/api/assistant/reminders/${id}/ack`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ action, snooze_minutes: snoozeMinutes }),
        });
      } catch {
        // Ignore offline errors
      }
    },
    [activeReminder]
  );

  // WebSocket connection to monitor-daemon
  useEffect(() => {
    let alive = true;
    let retryTimer: number | null = null;

    const connect = () => {
      if (!alive) return;
      const ws = new WebSocket(WS_URL);
      wsRef.current = ws;

      ws.onopen = () => {
        setConnected(true);
        refreshHistory();
      };

      ws.onmessage = (msg) => {
        try {
          const parsed: PetEvent = JSON.parse(msg.data);
          handleEvent(parsed);
        } catch {
          // Ignore malformed frame
        }
      };

      ws.onclose = () => {
        setConnected(false);
        wsRef.current = null;
        if (alive) {
          retryTimer = window.setTimeout(connect, 2500);
        }
      };
    };

    connect();
    return () => {
      alive = false;
      if (retryTimer) window.clearTimeout(retryTimer);
      wsRef.current?.close();
    };
  }, [handleEvent, refreshHistory]);

  // Listen for refresh-dashboard events from Tauri when Dashboard window is opened
  useEffect(() => {
    if (!isTauri() || !dashboardMode) return;
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const { listen } = await import("@tauri-apps/api/event");
        unlisten = await listen("refresh-dashboard", () => {
          refreshHistory();
        });
      } catch {
        // Ignore outside Tauri
      }
    })();
    return () => {
      if (unlisten) unlisten();
    };
  }, [dashboardMode, refreshHistory]);

  // Sleep after 30s of inactivity (Pet window only)
  useEffect(() => {
    if (dashboardMode) return;
    const interval = window.setInterval(() => {
      if (Date.now() - lastActivityRef.current > 30_000 && petState === "IDLE") {
        setIsSleeping(true);
      }
    }, 2000);
    return () => window.clearInterval(interval);
  }, [dashboardMode, petState]);

  // Restore & persist Pet window position in Tauri
  useEffect(() => {
    if (!isTauri() || dashboardMode) return;
    let unlisten: (() => void) | undefined;

    (async () => {
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const { PhysicalPosition } = await import("@tauri-apps/api/dpi");
        const win = getCurrentWindow();
        const saved = localStorage.getItem("aetherpet_pos_v2");
        if (saved) {
          const { x, y } = JSON.parse(saved);
          if (typeof x === "number" && typeof y === "number" && x >= 0 && y >= 0) {
            await win.setPosition(new PhysicalPosition(x, y));
          }
        }
        unlisten = await win.onMoved(({ payload }) => {
          if (payload.x >= 0 && payload.y >= 0) {
            localStorage.setItem(
              "aetherpet_pos_v2",
              JSON.stringify({ x: payload.x, y: payload.y })
            );
          }
        });
      } catch {
        // Ignore outside Tauri
      }
    })();

    return () => {
      if (unlisten) unlisten();
    };
  }, [dashboardMode]);

  const sendCommand = (cmd: Record<string, unknown>) => {
    if (wsRef.current?.readyState === WebSocket.OPEN) {
      wsRef.current.send(JSON.stringify(cmd));
    } else {
      fetch(`${API_BASE}/command`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(cmd),
      }).catch(() => {});
    }
  };

  const openDashboard = () => {
    if (isTauri()) {
      tauriInvoke("open_dashboard_window");
    } else {
      window.open("/?view=dashboard", "_blank");
    }
  };

  if (dashboardMode) {
    return (
      <Dashboard
        calls={calls}
        processStats={processStats}
        providerStats={providerStats}
        dayStats={dayStats}
        weekStats={weekStats}
        monthStats={monthStats}
        paused={paused}
        collectorMode={collectorMode}
        sessionCostUsd={sessionCostUsd}
        sessionTokens={sessionTokens}
        petLevel={petLevel}
        skinId={skinId}
        onChangeSkin={handleChangeSkin}
        connected={connected}
        onTogglePause={() =>
          sendCommand({ command: paused ? "resume" : "pause" })
        }
        onCleanupCa={() => sendCommand({ command: "cleanup_ca" })}
        onRefresh={refreshHistory}
        onQuitApp={isTauri() ? () => tauriInvoke("quit_app") : undefined}
      />
    );
  }

  const handlePetMouseDown = async (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement).closest("button")) return;
    if (e.detail === 2) {
      openDashboard();
      return;
    }
    if (isTauri()) {
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        await getCurrentWindow().startDragging();
      } catch {
        // Ignore outside Tauri
      }
    }
  };

  return (
    <div className={`app-root ${!isTauri() ? "web-backdrop" : ""}`}>
      <div
        className={`pet-stage ${isHovered ? "hovered" : ""}`}
        onMouseEnter={() => {
          setIsHovered(true);
          tauriInvoke("set_click_through", { ignore: false });
        }}
        onMouseLeave={() => {
          setIsHovered(false);
          tauriInvoke("set_click_through", { ignore: true });
        }}
      >
        {activeReminder ? (
          <div className="speech-bubble assistant">
            <div className="bubble-meta">
              <span className="bubble-app">{activeReminder.app_name}</span>
              <span
                className={`bubble-mode ${
                  activeReminder.processing_mode === "no_ai" ? "no-ai" : "use-ai"
                }`}
              >
                {activeReminder.processing_mode === "no_ai" ? "Rule · No-AI" : "AI Summary"}
              </span>
            </div>
            <div className="bubble-body">{activeReminder.message}</div>
            <div className="bubble-actions">
              <button
                type="button"
                className="bubble-btn primary"
                onClick={() => ackActiveReminder("replied")}
              >
                Replied
              </button>
              <button
                type="button"
                className="bubble-btn"
                onClick={() => ackActiveReminder("snooze", 15)}
              >
                15m later
              </button>
              <button
                type="button"
                className="bubble-btn"
                onClick={() => ackActiveReminder("dismiss")}
                title="Dismiss"
              >
                ✕
              </button>
            </div>
          </div>
        ) : (
          bubbleText && (
            <div className={`speech-bubble ${petState.toLowerCase()}`}>
              {bubbleText}
            </div>
          )
        )}

        <div
          className="pet-hitbox"
          data-tauri-drag-region
          onMouseDown={handlePetMouseDown}
          title="Drag to move · Double-click to open Dashboard"
        >
          <PetCanvas
            state={petState}
            tps={tps}
            isSleeping={isSleeping}
            paused={paused}
            level={petLevel.level}
            accentColor={petLevel.accentColor}
            justLeveledUp={justLeveledUp}
            skinId={skinId}
          />
        </div>

        <div className={`pet-hud ${isHovered ? "visible" : ""}`}>
          <div
            className="pet-xp-strip"
            title={
              petLevel.isMaxLevel
                ? `Lv.${petLevel.level} ${petLevel.title} · ${petLevel.totalXp.toLocaleString()} XP (MAX)`
                : `Lv.${petLevel.level} ${petLevel.title} · ${petLevel.xpInLevel.toLocaleString()} / ${petLevel.xpNeededForNext?.toLocaleString()} XP`
            }
          >
            <span
              className="pet-lv-tag"
              style={{ color: petLevel.accentColor }}
            >
              Lv.{petLevel.level}
            </span>
            <div className="pet-xp-track">
              <div
                className="pet-xp-fill"
                style={{
                  width: `${Math.max(4, petLevel.progress)}%`,
                  background: petLevel.accentColor,
                }}
              />
            </div>
            <span className="pet-xp-pct">
              {petLevel.isMaxLevel ? "MAX" : `${Math.floor(petLevel.progress)}%`}
            </span>
          </div>

          <div className="pet-pills">
            {activeBadge && <span className="pill provider">{activeBadge}</span>}
            <button className="pill action" onClick={openDashboard}>
              {paused ? "Paused" : connected ? "Live" : "Demo"} ·{" "}
              {sessionTokens.toLocaleString()} tok · ${sessionCostUsd.toFixed(3)}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
