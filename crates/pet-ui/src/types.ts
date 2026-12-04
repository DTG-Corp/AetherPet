export type PetAnimationState =
  | "IDLE"
  | "CATCHING"
  | "EATING_TOKENS"
  | "CELEBRATE"
  | "PANIC";

export type ChatScope = "private" | "group";
export type ProcessingMode = "no_ai" | "use_ai";

export type PetEvent =
  | {
      type: "connection_started";
      connection_id: number;
      pid: number;
      process_name: string;
      container_name: string | null;
      provider: string | { unknown: string };
      model: string;
      timestamp_ms: number;
    }
  | {
      type: "token_chunk_received";
      connection_id: number;
      delta_tokens: number;
      current_tps: number;
      text_preview: string | null;
    }
  | {
      type: "request_completed";
      connection_id: number;
      prompt_tokens: number;
      completion_tokens: number;
      cost_usd: number;
      ttft_ms: number;
      total_ms: number;
    }
  | {
      type: "alert_triggered";
      reason: "high_cost" | "loop_detected" | "rate_limit";
      message: string;
    }
  | {
      type: "status_changed";
      paused: boolean;
      collector_mode: string;
      active_connections: number;
    }
  | {
      type: "assistant_reminder";
      reminder_id: number;
      app_name: string;
      chat_scope: ChatScope;
      processing_mode: ProcessingMode;
      sender: string;
      group_name: string | null;
      message: string;
      unreplied_minutes: number;
      timestamp_ms: number;
    }
  | {
      type: "assistant_reminder_acked";
      reminder_id: number;
      action: string;
    };

export interface ScopeRuleConfig {
  enabled: boolean;
  processing_mode: ProcessingMode;
  delay_minutes: number;
  repeat_interval_minutes: number;
  custom_template: string;
  required_keywords: string[];
  ignored_senders: string[];
}

export interface AssistantAiConfig {
  endpoint_url: string;
  model: string;
  api_key: string;
  system_prompt: string;
}

export interface AssistantConfig {
  enabled: boolean;
  notification_watcher_enabled: boolean;
  watched_apps: string[];
  private_rule: ScopeRuleConfig;
  group_rule: ScopeRuleConfig;
  quiet_hours_start: string | null;
  quiet_hours_end: string | null;
  ai: AssistantAiConfig;
}

export interface AssistantReminderRecord {
  id: number;
  app_name: string;
  conversation_key: string;
  sender: string;
  group_name: string | null;
  chat_scope: ChatScope;
  processing_mode: ProcessingMode;
  last_preview: string;
  last_rendered_message: string | null;
  first_unread_at_ms: number;
  last_incoming_at_ms: number;
  last_reminded_at_ms: number | null;
  snoozed_until_ms: number | null;
  status: string;
  reminder_count: number;
}

export interface BrowserAxStatus {
  available: boolean;
  detail: string;
  scanned_windows: number;
  matched_count: number;
}

export interface WatcherStatus {
  platform: string;
  mode: string;
  available: boolean;
  detail: string;
  last_poll_ms: number | null;
  ingested_count: number;
  browser_ax?: BrowserAxStatus;
}

export interface LlmCallRecord {
  id: number | null;
  connection_id: number;
  pid: number;
  process_name: string;
  container_name: string | null;
  provider: string;
  model: string;
  prompt_preview: string;
  response_preview: string;
  prompt_tokens: number;
  completion_tokens: number;
  cost_usd: number;
  ttft_ms: number;
  total_ms: number;
  status_code: number;
  created_at_ms: number;
}

export interface ProcessCostSummary {
  process_name: string;
  request_count: number;
  total_prompt_tokens: number;
  total_completion_tokens: number;
  total_cost_usd: number;
}

export interface ProviderCostSummary {
  provider: string;
  request_count: number;
  total_prompt_tokens: number;
  total_completion_tokens: number;
  total_cost_usd: number;
}

export interface PeriodCostSummary {
  period: string;
  request_count: number;
  total_prompt_tokens: number;
  total_completion_tokens: number;
  total_cost_usd: number;
}

export function formatProviderName(p: string | { unknown: string }): string {
  if (typeof p === "string") {
    switch (p) {
      case "open_ai":
        return "OpenAI";
      case "anthropic":
        return "Anthropic";
      case "google_gemini":
        return "Gemini";
      case "xai_grok":
        return "xAI Grok";
      case "groq":
        return "Groq";
      case "open_router":
        return "OpenRouter";
      case "deep_seek":
        return "DeepSeek";
      case "ollama":
        return "Ollama";
      default:
        return p;
    }
  }
  return p.unknown || "LLM";
}
