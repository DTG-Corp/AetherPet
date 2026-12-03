export type PetAnimationState =
  | "IDLE"
  | "CATCHING"
  | "EATING_TOKENS"
  | "CELEBRATE"
  | "PANIC";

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
    };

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
