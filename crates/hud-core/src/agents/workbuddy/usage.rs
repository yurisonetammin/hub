//! Token usage schema parser for WorkBuddy, CodeBuddy, and CodeBuddy CN JSONL turns.
//! Supports `message.usage`, `providerData.usage`, `providerData.rawUsage`, and top-level `usage`.
use crate::agents::common::is_local_provider_url;
use crate::agents::registry;
use crate::protocol::AgentKind;
use serde_json::Value;

pub struct ParsedUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub model: String,
    pub model_provider: Option<String>,
    pub is_local_free: bool,
    pub stable_id: Option<String>,
}

pub fn extract_usage(agent: AgentKind, v: &Value) -> Option<ParsedUsage> {
    let is_turn_item = v["type"] == "function_call"
        || (v["type"] == "message" && v["role"] == "assistant")
        || v["type"] == "assistant";
    let completed = v["status"].is_null() || v["status"] == "completed";
    if !is_turn_item || !completed {
        return None;
    }
    let p = &v["providerData"];
    let u = [&v["message"]["usage"], &p["usage"], &p["rawUsage"], &v["usage"]]
        .into_iter()
        .find(|cand| cand.is_object())?;

    let listed = positive_u64(
        u,
        &[
            "cache_read_input_tokens",
            "cacheReadInputTokens",
            "cacheTokens",
            "prompt_cache_hit_tokens",
            "cached_tokens",
        ],
    );
    let details = first_val(
        u,
        &[
            "inputTokensDetails",
            "input_tokens_details",
            "prompt_tokens_details",
        ],
    );
    let detailed = details.and_then(|d| {
        if let Some(items) = d.as_array() {
            let vals: Vec<u64> = items
                .iter()
                .filter_map(|item| item.get("cached_tokens"))
                .map(val_u64)
                .collect();
            (!vals.is_empty()).then(|| vals.iter().sum())
        } else {
            d.get("cached_tokens").map(val_u64)
        }
    });
    let read = listed.or(detailed).unwrap_or(0);
    let input = first_val(u, &["input_tokens", "inputTokens", "prompt_tokens"])
        .map(val_u64)
        .unwrap_or(0);
    let output = first_val(u, &["output_tokens", "outputTokens", "completion_tokens"])
        .map(val_u64)
        .unwrap_or(0);
    let write = positive_u64(
        u,
        &[
            "cache_creation_input_tokens",
            "cacheCreationInputTokens",
            "cachedWriteTokens",
            "prompt_cache_write_tokens",
        ],
    )
    .unwrap_or(0);
    let reasoning = first_val(
        u,
        &[
            "completion_thinking_tokens",
            "completionThinkingTokens",
            "reasoningTokens",
            "reasoning_tokens",
        ],
    )
    .map(val_u64)
    .unwrap_or(0);

    let inclusive = (listed.is_none() && detailed.is_some())
        || first_val(u, &["total_tokens", "totalTokens"]).map(val_u64) == input.checked_add(output);
    let fresh = if let Some(miss) = first_val(u, &["cachedMissTokens", "cacheMissTokens"]) {
        val_u64(miss) + if inclusive { 0 } else { write }
    } else if inclusive {
        if read > input {
            return None;
        }
        input - read
    } else {
        input + write
    };
    let out_total = output + if inclusive { 0 } else { reasoning };
    let write = write.min(fresh);
    let reasoning = reasoning.min(out_total);

    let req_model_id = non_empty(&p["requestModelId"]);
    let model = non_empty(&p["model"])
        .or(req_model_id)
        .or_else(|| non_empty(&v["message"]["model"]))
        .or_else(|| non_empty(&v["model"]))
        .unwrap_or_else(|| registry::descriptor(agent).default_model)
        .to_owned();
    let local_route = req_model_id
        .and_then(|r| r.strip_prefix("custom-local:"))
        .map(str::to_owned);
    let model_provider = local_route
        .clone()
        .or_else(|| non_empty(&p["provider"]).map(str::to_owned));
    let is_local_free = local_route.is_some()
        || model_provider
            .as_deref()
            .is_some_and(is_local_provider_url);

    let stable_id = non_empty(&p["messageId"])
        .map(|s| format!("message:{s}"))
        .or_else(|| non_empty(&p["traceId"]).map(|s| format!("trace:{s}")))
        .or_else(|| non_empty(&v["id"]).map(|s| format!("item:{s}")));

    Some(ParsedUsage {
        input_tokens: fresh - write,
        output_tokens: out_total - reasoning,
        reasoning_tokens: reasoning,
        cache_read_tokens: read,
        cache_write_tokens: write,
        model,
        model_provider,
        is_local_free,
        stable_id,
    })
}

fn non_empty(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.trim().is_empty())
}

fn val_u64(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0)
}

fn first_val<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| v.get(*k).filter(|val| !val.is_null()))
}

fn positive_u64(v: &Value, keys: &[&str]) -> Option<u64> {
    let vals: Vec<u64> = keys.iter().filter_map(|k| v.get(*k)).map(val_u64).collect();
    vals.iter().find(|n| **n > 0).copied().or_else(|| vals.first().copied())
}
