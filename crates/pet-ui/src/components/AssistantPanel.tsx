import React, { useCallback, useEffect, useState } from "react";
import { Bell, Bot, Check, Clock, Save, Send, ShieldCheck } from "lucide-react";
import {
  AssistantConfig,
  AssistantReminderRecord,
  ChatScope,
  ProcessingMode,
  ScopeRuleConfig,
  WatcherStatus,
} from "../types";

const API_BASE = "http://127.0.0.1:7878";

const DEFAULT_CONFIG: AssistantConfig = {
  enabled: true,
  notification_watcher_enabled: true,
  watched_apps: [
    "Zalo",
    "Telegram",
    "WhatsApp",
    "Slack",
    "Messenger",
    "Google Chrome",
    "Microsoft Edge",
    "Safari",
    "Arc",
    "Microsoft Outlook",
  ],
  private_rule: {
    enabled: true,
    processing_mode: "no_ai",
    delay_minutes: 15,
    repeat_interval_minutes: 30,
    custom_template:
      "Tin nhắn riêng từ {sender} ({app}) đã {minutes} phút chưa trả lời!",
    required_keywords: [],
    ignored_senders: [],
  },
  group_rule: {
    enabled: true,
    processing_mode: "use_ai",
    delay_minutes: 10,
    repeat_interval_minutes: 60,
    custom_template:
      "Nhóm {group} ({app}) có tin từ {sender} chưa xem ({minutes}p): {preview}",
    required_keywords: [],
    ignored_senders: [],
  },
  quiet_hours_start: "23:00",
  quiet_hours_end: "07:00",
  ai: {
    endpoint_url: "http://127.0.0.1:11434/v1/chat/completions",
    model: "qwen2.5:7b",
    api_key: "",
    system_prompt:
      "Tóm tắt ngắn gọn tối đa 1-2 câu tiếng Việt nội dung quan trọng từ tin nhắn hội nhóm sau để hiển thị trên bong bóng nhắc nhở:",
  },
};

function parseCsv(raw: string): string[] {
  return raw
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

interface ScopeRuleEditorProps {
  title: string;
  subtitle: string;
  rule: ScopeRuleConfig;
  onChange: (next: ScopeRuleConfig) => void;
}

const ScopeRuleEditor: React.FC<ScopeRuleEditorProps> = ({
  title,
  subtitle,
  rule,
  onChange,
}) => {
  return (
    <div className="dash-card">
      <div className="section-header-row">
        <div>
          <div className="section-label">{title}</div>
          <div className="assistant-sub">{subtitle}</div>
        </div>
        <label className="assistant-switch">
          <input
            type="checkbox"
            checked={rule.enabled}
            onChange={(e) => onChange({ ...rule, enabled: e.target.checked })}
          />
          <span>{rule.enabled ? "Bật" : "Tắt"}</span>
        </label>
      </div>

      <div className="seg-tabs assistant-mode-tabs">
        <button
          type="button"
          className={`seg-btn ${rule.processing_mode === "no_ai" ? "active" : ""}`}
          onClick={() => onChange({ ...rule, processing_mode: "no_ai" as ProcessingMode })}
        >
          <ShieldCheck size={12} />
          Không dùng AI
        </button>
        <button
          type="button"
          className={`seg-btn ${rule.processing_mode === "use_ai" ? "active" : ""}`}
          onClick={() => onChange({ ...rule, processing_mode: "use_ai" as ProcessingMode })}
        >
          <Bot size={12} />
          Dùng AI tóm tắt
        </button>
      </div>

      <div className="assistant-grid-2">
        <label className="assistant-field">
          <span>Nhắc sau (phút)</span>
          <input
            type="number"
            min={0}
            max={1440}
            value={rule.delay_minutes}
            onChange={(e) =>
              onChange({ ...rule, delay_minutes: Math.max(0, Number(e.target.value) || 0) })
            }
          />
        </label>
        <label className="assistant-field">
          <span>Lặp lại (phút, 0 = 1 lần)</span>
          <input
            type="number"
            min={0}
            max={1440}
            value={rule.repeat_interval_minutes}
            onChange={(e) =>
              onChange({
                ...rule,
                repeat_interval_minutes: Math.max(0, Number(e.target.value) || 0),
              })
            }
          />
        </label>
      </div>

      <label className="assistant-field">
        <span>
          Câu nhắc tuỳ chỉnh <small>({" {sender}, {app}, {minutes}, {preview}, {group}"})</small>
        </span>
        <textarea
          rows={2}
          value={rule.custom_template}
          onChange={(e) => onChange({ ...rule, custom_template: e.target.value })}
        />
      </label>

      <div className="assistant-grid-2">
        <label className="assistant-field">
          <span>Từ khóa bắt buộc</span>
          <input
            type="text"
            placeholder="gấp, apply, họp..."
            value={rule.required_keywords.join(", ")}
            onChange={(e) =>
              onChange({ ...rule, required_keywords: parseCsv(e.target.value) })
            }
          />
        </label>
        <label className="assistant-field">
          <span>Bỏ qua người gửi / nhóm</span>
          <input
            type="text"
            placeholder="Bot, Quảng cáo..."
            value={rule.ignored_senders.join(", ")}
            onChange={(e) =>
              onChange({ ...rule, ignored_senders: parseCsv(e.target.value) })
            }
          />
        </label>
      </div>
    </div>
  );
};

export const AssistantPanel: React.FC = () => {
  const [config, setConfig] = useState<AssistantConfig>(DEFAULT_CONFIG);
  const [watcherStatus, setWatcherStatus] = useState<WatcherStatus | null>(null);
  const [reminders, setReminders] = useState<AssistantReminderRecord[]>([]);
  const [saving, setSaving] = useState(false);
  const [saveNote, setSaveNote] = useState<string | null>(null);

  const [testApp, setTestApp] = useState("Zalo");
  const [testScope, setTestScope] = useState<ChatScope>("private");
  const [testSender, setTestSender] = useState("Anh Minh");
  const [testGroup, setTestGroup] = useState("Team Dự Án");
  const [testBody, setTestBody] = useState("Chiều nay 15h họp chốt kế hoạch nhé!");

  const loadAll = useCallback(async () => {
    try {
      const [cfgRes, stRes, remRes] = await Promise.all([
        fetch(`${API_BASE}/api/assistant/config`),
        fetch(`${API_BASE}/api/assistant/status`),
        fetch(`${API_BASE}/api/assistant/reminders`),
      ]);
      if (cfgRes.ok) setConfig(await cfgRes.json());
      if (stRes.ok) setWatcherStatus(await stRes.json());
      if (remRes.ok) setReminders(await remRes.json());
    } catch {
      // Daemon offline fallback
    }
  }, []);

  useEffect(() => {
    loadAll();
  }, [loadAll]);

  const handleSave = async () => {
    setSaving(true);
    setSaveNote(null);
    try {
      const res = await fetch(`${API_BASE}/api/assistant/config`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(config),
      });
      if (res.ok) {
        setConfig(await res.json());
        setSaveNote("Đã lưu cấu hình trợ lý!");
      } else {
        setSaveNote("Lưu thất bại.");
      }
    } catch {
      setSaveNote("Không kết nối được daemon.");
    } finally {
      setSaving(false);
      window.setTimeout(() => setSaveNote(null), 2500);
    }
  };

  const handleTest = async () => {
    const now = Date.now();
    try {
      await fetch(`${API_BASE}/api/assistant/test`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          app_name: testApp,
          conversation_key: `${testApp.toLowerCase()}:${testScope}:${
            testScope === "group" ? testGroup.toLowerCase() : testSender.toLowerCase()
          }`,
          sender: testSender,
          group_name: testScope === "group" ? testGroup : null,
          chat_scope: testScope,
          body_preview: testBody,
          timestamp_ms: now - 16 * 60_000,
        }),
      });
      loadAll();
    } catch {
      // Ignore offline
    }
  };

  const handleAck = async (
    id: number,
    action: "replied" | "snooze" | "dismiss",
    snoozeMinutes?: number
  ) => {
    try {
      await fetch(`${API_BASE}/api/assistant/reminders/${id}/ack`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ action, snooze_minutes: snoozeMinutes }),
      });
      loadAll();
    } catch {
      // Ignore
    }
  };

  const applyPreset = (presetId: "balanced" | "strict_no_ai" | "outlook_apply") => {
    if (presetId === "balanced") {
      setConfig({
        ...DEFAULT_CONFIG,
        ai: config.ai,
      });
      setSaveNote("Đã nạp mẫu: Cân bằng (Riêng tư No-AI · Nhóm AI). Bấm Lưu cài đặt để áp dụng.");
    } else if (presetId === "strict_no_ai") {
      setConfig({
        ...DEFAULT_CONFIG,
        private_rule: { ...DEFAULT_CONFIG.private_rule, processing_mode: "no_ai" },
        group_rule: { ...DEFAULT_CONFIG.group_rule, processing_mode: "no_ai" },
        ai: config.ai,
      });
      setSaveNote("Đã nạp mẫu: 100% No-AI (Bảo mật tuyệt đối). Bấm Lưu cài đặt để áp dụng.");
    } else {
      setConfig({
        ...DEFAULT_CONFIG,
        private_rule: {
          ...DEFAULT_CONFIG.private_rule,
          processing_mode: "no_ai",
          delay_minutes: 5,
          required_keywords: ["Apply", "Interview", "Deadline", "Urgent", "Phỏng vấn", "Offer"],
          custom_template: "Việc gấp ({app}): {sender} — {preview} ({minutes}p chưa xem)",
        },
        group_rule: {
          ...DEFAULT_CONFIG.group_rule,
          delay_minutes: 10,
          required_keywords: ["Apply", "Deadline", "Urgent", "Deploy"],
        },
        ai: config.ai,
      });
      setSaveNote("Đã nạp mẫu: Outlook & Apply (nhắc nhanh 5p). Bấm Lưu cài đặt để áp dụng.");
    }
    window.setTimeout(() => setSaveNote(null), 3500);
  };

  return (
    <>
      {/* Starter Presets */}
      <div className="dash-section">
        <div className="section-header-row">
          <div className="section-label">Mẫu cài đặt nhanh (Starter Presets)</div>
          <div className="seg-tabs">
            <button
              type="button"
              className="seg-btn"
              onClick={() => applyPreset("balanced")}
            >
              Cân bằng (Mặc định)
            </button>
            <button
              type="button"
              className="seg-btn"
              onClick={() => applyPreset("strict_no_ai")}
            >
              100% No-AI
            </button>
            <button
              type="button"
              className="seg-btn"
              onClick={() => applyPreset("outlook_apply")}
            >
              Outlook &amp; Apply
            </button>
          </div>
        </div>
      </div>

      {/* Status & Global Controls */}
      <div className="dash-section" data-tour="assistant-watchers">
        <div className="dash-card assistant-status-bar">
          <div className="assistant-status-left">
            <Bell size={15} />
            <div>
              <div className="section-label" style={{ marginBottom: 2 }}>
                OS &amp; Browser Watchers ({watcherStatus?.platform ?? "macos"} · Hợp pháp)
              </div>
              <div className="assistant-sub">
                <strong>Notification DB:</strong>{" "}
                {watcherStatus?.detail ?? "Đọc thông báo hệ thống (read-only)."}
              </div>
              <div className="assistant-sub">
                <strong>Browser / Outlook (AXUIElement):</strong>{" "}
                {watcherStatus?.browser_ax?.detail ?? "Đang khởi tạo..."}
              </div>
            </div>
          </div>
          <div className="assistant-status-actions">
            <label className="assistant-switch">
              <input
                type="checkbox"
                checked={config.enabled}
                onChange={(e) => setConfig({ ...config, enabled: e.target.checked })}
              />
              <span>Trợ lý</span>
            </label>
            <label className="assistant-switch">
              <input
                type="checkbox"
                checked={config.notification_watcher_enabled}
                onChange={(e) =>
                  setConfig({ ...config, notification_watcher_enabled: e.target.checked })
                }
              />
              <span>Watcher</span>
            </label>
            <button className="btn-pill resume" onClick={handleSave} disabled={saving}>
              <Save size={12} />
              {saving ? "Đang lưu..." : "Lưu cài đặt"}
            </button>
          </div>
        </div>
        {saveNote && <div className="assistant-toast">{saveNote}</div>}
      </div>

      {/* Scope Rules: Private (No-AI default) vs Group (AI default) */}
      <div className="dash-section" data-tour="assistant-rules">
        <div className="dash-grid-2">
          <ScopeRuleEditor
            title="Tin nhắn riêng tư (1-1)"
            subtitle="Mặc định KHÔNG dùng AI · tự nhắc theo mẫu"
            rule={config.private_rule}
            onChange={(private_rule) => setConfig({ ...config, private_rule })}
          />
          <ScopeRuleEditor
            title="Tin nhắn hội nhóm (Group)"
            subtitle="Tuỳ chọn Dùng AI tóm tắt hoặc Rule nội bộ"
            rule={config.group_rule}
            onChange={(group_rule) => setConfig({ ...config, group_rule })}
          />
        </div>
      </div>

      {/* Watched Apps, Quiet Hours & AI Config */}
      <div className="dash-section">
        <div className="dash-grid-2">
          <div className="dash-card">
            <div className="section-label">Ứng dụng theo dõi &amp; Giờ yên tĩnh</div>
            <label className="assistant-field">
              <span>Ứng dụng / Trình duyệt (cách nhau dấu phẩy)</span>
              <input
                type="text"
                value={config.watched_apps.join(", ")}
                onChange={(e) =>
                  setConfig({ ...config, watched_apps: parseCsv(e.target.value) })
                }
              />
            </label>
            <div className="assistant-grid-2">
              <label className="assistant-field">
                <span>Quiet Hours bắt đầu</span>
                <input
                  type="text"
                  placeholder="23:00"
                  value={config.quiet_hours_start ?? ""}
                  onChange={(e) =>
                    setConfig({
                      ...config,
                      quiet_hours_start: e.target.value.trim() || null,
                    })
                  }
                />
              </label>
              <label className="assistant-field">
                <span>Quiet Hours kết thúc</span>
                <input
                  type="text"
                  placeholder="07:00"
                  value={config.quiet_hours_end ?? ""}
                  onChange={(e) =>
                    setConfig({
                      ...config,
                      quiet_hours_end: e.target.value.trim() || null,
                    })
                  }
                />
              </label>
            </div>
          </div>

          <div className="dash-card">
            <div className="section-label">Cấu hình AI (chỉ gọi khi chọn Dùng AI)</div>
            <div className="assistant-grid-2">
              <label className="assistant-field">
                <span>Endpoint (Ollama local)</span>
                <input
                  type="text"
                  value={config.ai.endpoint_url}
                  onChange={(e) =>
                    setConfig({
                      ...config,
                      ai: { ...config.ai, endpoint_url: e.target.value },
                    })
                  }
                />
              </label>
              <label className="assistant-field">
                <span>Model</span>
                <input
                  type="text"
                  value={config.ai.model}
                  onChange={(e) =>
                    setConfig({
                      ...config,
                      ai: { ...config.ai, model: e.target.value },
                    })
                  }
                />
              </label>
            </div>
            <label className="assistant-field">
              <span>System Prompt tóm tắt</span>
              <textarea
                rows={2}
                value={config.ai.system_prompt}
                onChange={(e) =>
                  setConfig({
                    ...config,
                    ai: { ...config.ai, system_prompt: e.target.value },
                  })
                }
              />
            </label>
          </div>
        </div>
      </div>

      {/* Quick Test Simulator */}
      <div className="dash-section" data-tour="assistant-test">
        <div className="section-label">Thử nghiệm bong bóng nhắc nhở</div>
        <div className="assistant-test-row">
          <select
            className="filter-select"
            value={testApp}
            onChange={(e) => setTestApp(e.target.value)}
          >
            <option value="Zalo">Zalo</option>
            <option value="Telegram">Telegram</option>
            <option value="WhatsApp">WhatsApp</option>
            <option value="Google Chrome">Google Chrome (Outlook)</option>
            <option value="Microsoft Outlook">Microsoft Outlook</option>
          </select>
          <select
            className="filter-select"
            value={testScope}
            onChange={(e) => setTestScope(e.target.value as ChatScope)}
          >
            <option value="private">Riêng tư (1-1)</option>
            <option value="group">Hội nhóm (Group)</option>
          </select>
          <input
            type="text"
            className="assistant-input-sm"
            placeholder="Người gửi"
            value={testSender}
            onChange={(e) => setTestSender(e.target.value)}
          />
          {testScope === "group" && (
            <input
              type="text"
              className="assistant-input-sm"
              placeholder="Tên nhóm"
              value={testGroup}
              onChange={(e) => setTestGroup(e.target.value)}
            />
          )}
          <input
            type="text"
            className="assistant-test-body"
            placeholder="Nội dung tin nhắn..."
            value={testBody}
            onChange={(e) => setTestBody(e.target.value)}
          />
          <button className="btn-pill resume" onClick={handleTest}>
            <Send size={12} />
            Gửi test lên Pet
          </button>
        </div>
      </div>

      {/* Tracked Reminders List */}
      <div className="dash-section calls-section">
        <div className="section-label">Tin nhắn đang theo dõi ({reminders.length})</div>
        <div className="calls-list">
          {reminders.length === 0 ? (
            <div className="empty-state">
              Chưa có thông báo nào. Bấm &ldquo;Gửi test lên Pet&rdquo; hoặc chờ Notification / Browser Watcher.
            </div>
          ) : (
            reminders.map((r) => (
              <div key={r.id} className="call-item">
                <div className="call-top">
                  <span className="call-proc">{r.app_name}</span>
                  <span className="call-model">
                    {r.group_name ? `${r.group_name} · ${r.sender}` : r.sender}
                  </span>
                  <span
                    className={`pill-mode ${
                      r.processing_mode === "no_ai" ? "no-ai" : "use-ai"
                    }`}
                  >
                    {r.processing_mode === "no_ai" ? "No-AI" : "AI"}
                  </span>
                  <span className="call-cost">{r.status}</span>
                </div>
                <div className="assistant-reminder-row">
                  <div className="call-preview">
                    {r.last_rendered_message ?? r.last_preview}
                  </div>
                  <div className="assistant-row-actions">
                    <button
                      className="btn-mini"
                      onClick={() => handleAck(r.id, "replied")}
                      title="Đánh dấu đã trả lời"
                    >
                      <Check size={12} />
                    </button>
                    <button
                      className="btn-mini"
                      onClick={() => handleAck(r.id, "snooze", 15)}
                      title="Nhắc lại sau 15 phút"
                    >
                      <Clock size={12} />
                    </button>
                  </div>
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </>
  );
};
