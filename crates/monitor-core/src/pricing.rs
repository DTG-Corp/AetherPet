//! Token counting (`tiktoken-rs`) and LLM pricing calculation.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tiktoken_rs::{cl100k_base, o200k_base, CoreBPE};

/// Price in USD per 1,000,000 tokens.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModelPrice {
    pub input_per_million_usd: f64,
    pub output_per_million_usd: f64,
}

/// Lookup table mapping model name prefixes to USD token pricing.
#[derive(Debug, Clone)]
pub struct PricingTable {
    entries: Vec<(String, ModelPrice)>,
}

const DEFAULT_PRICING_JSON: &str = r#"{
  "gpt-4o-mini": { "input_per_million_usd": 0.15, "output_per_million_usd": 0.60 },
  "gpt-4o": { "input_per_million_usd": 2.50, "output_per_million_usd": 10.00 },
  "gpt-4.1-mini": { "input_per_million_usd": 0.40, "output_per_million_usd": 1.60 },
  "gpt-4.1": { "input_per_million_usd": 2.00, "output_per_million_usd": 8.00 },
  "o3-mini": { "input_per_million_usd": 1.10, "output_per_million_usd": 4.40 },
  "o3": { "input_per_million_usd": 2.00, "output_per_million_usd": 8.00 },
  "o1": { "input_per_million_usd": 15.00, "output_per_million_usd": 60.00 },
  "claude-3-5-haiku": { "input_per_million_usd": 0.80, "output_per_million_usd": 4.00 },
  "claude-3-5-sonnet": { "input_per_million_usd": 3.00, "output_per_million_usd": 15.00 },
  "claude-3-7-sonnet": { "input_per_million_usd": 3.00, "output_per_million_usd": 15.00 },
  "claude-sonnet-4": { "input_per_million_usd": 3.00, "output_per_million_usd": 15.00 },
  "claude-opus-4": { "input_per_million_usd": 15.00, "output_per_million_usd": 75.00 },
  "gemini-2.5-flash": { "input_per_million_usd": 0.15, "output_per_million_usd": 0.60 },
  "gemini-2.5-pro": { "input_per_million_usd": 1.25, "output_per_million_usd": 10.00 },
  "gemini-2.0-flash": { "input_per_million_usd": 0.10, "output_per_million_usd": 0.40 },
  "gemini-4": { "input_per_million_usd": 1.25, "output_per_million_usd": 10.00 },
  "gemini-3": { "input_per_million_usd": 1.25, "output_per_million_usd": 10.00 },
  "llama-3.3-70b": { "input_per_million_usd": 0.59, "output_per_million_usd": 0.79 },
  "deepseek-chat": { "input_per_million_usd": 0.27, "output_per_million_usd": 1.10 },
  "deepseek-reasoner": { "input_per_million_usd": 0.55, "output_per_million_usd": 2.19 },
  "grok-3-mini": { "input_per_million_usd": 0.30, "output_per_million_usd": 0.50 },
  "grok-3": { "input_per_million_usd": 3.00, "output_per_million_usd": 15.00 },
  "grok-2": { "input_per_million_usd": 2.00, "output_per_million_usd": 10.00 }
}"#;

impl Default for PricingTable {
    fn default() -> Self {
        Self::from_json(DEFAULT_PRICING_JSON).expect("built-in pricing JSON must be valid")
    }
}

impl PricingTable {
    /// Parses a pricing JSON map of `model_prefix -> ModelPrice`.
    pub fn from_json(json_str: &str) -> Result<Self, serde_json::Error> {
        let map: HashMap<String, ModelPrice> = serde_json::from_str(json_str)?;
        let mut entries: Vec<(String, ModelPrice)> = map.into_iter().collect();
        // Sort longest prefix first so `gpt-4o-mini` matches before `gpt-4o`.
        entries.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
        Ok(Self { entries })
    }

    /// Finds the best matching price for a model identifier, or `None` for local/unknown models.
    pub fn price_for(&self, model: &str) -> Option<ModelPrice> {
        let lower = model.to_ascii_lowercase();
        let normalized = lower.split('/').next_back().unwrap_or(&lower);
        self.entries
            .iter()
            .find(|(prefix, _)| normalized.starts_with(prefix) || normalized.contains(prefix))
            .map(|(_, price)| *price)
    }

    /// Computes total USD cost for prompt and completion token counts.
    pub fn estimate_cost_usd(&self, model: &str, prompt_tokens: u32, completion_tokens: u32) -> f64 {
        let Some(price) = self.price_for(model) else {
            return 0.0;
        };
        let input_cost = (prompt_tokens as f64 / 1_000_000.0) * price.input_per_million_usd;
        let output_cost = (completion_tokens as f64 / 1_000_000.0) * price.output_per_million_usd;
        input_cost + output_cost
    }
}

/// Wrapper around `tiktoken-rs` BPE encoders for fast fallback token counting.
pub struct TokenCounter {
    cl100k: Option<CoreBPE>,
    o200k: Option<CoreBPE>,
}

impl Default for TokenCounter {
    fn default() -> Self {
        Self::new()
    }
}

impl TokenCounter {
    pub fn new() -> Self {
        Self {
            cl100k: cl100k_base().ok(),
            o200k: o200k_base().ok(),
        }
    }

    /// Counts tokens in `text` for a given model name, falling back to char/4 heuristic if BPE init fails.
    pub fn count(&self, model: &str, text: &str) -> u32 {
        if text.is_empty() {
            return 0;
        }
        let lower = model.to_ascii_lowercase();
        let bpe = if lower.contains("gpt-4o")
            || lower.contains("gpt-4.1")
            || lower.starts_with("o1")
            || lower.starts_with("o3")
        {
            self.o200k.as_ref().or(self.cl100k.as_ref())
        } else {
            self.cl100k.as_ref()
        };

        match bpe {
            Some(encoder) => encoder.encode_ordinary(text).len() as u32,
            None => (text.len() as u32).div_ceil(4),
        }
    }
}
