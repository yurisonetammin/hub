use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub(crate) struct RelayPrices {
    pub(crate) group_ratio: f64,
    models: BTreeMap<String, [f64; 4]>,
}

impl RelayPrices {
    pub(crate) fn count(&self) -> usize {
        self.models.len()
    }

    pub(crate) fn rate(&self, model: &str) -> Option<[f64; 4]> {
        if let Some(rate) = self.models.get(model) {
            return Some(*rate);
        }
        let key = normalized_model(model);
        let mut candidates = self
            .models
            .iter()
            .filter_map(|(name, rates)| (normalized_model(name) == key).then_some(*rates));
        let first = candidates.next()?;
        candidates.all(|rate| rate == first).then_some(first)
    }
}

fn normalized_model(name: &str) -> String {
    let without_prefix = name.rsplit('/').next().unwrap_or(name);
    let base = without_prefix
        .rsplit_once('-')
        .and_then(|(base, suffix)| {
            (suffix.len() == 8 && suffix.bytes().all(|digit| digit.is_ascii_digit()))
                .then_some(base)
        })
        .unwrap_or(without_prefix);
    base.to_ascii_lowercase().replace('.', "-")
}

pub(super) fn parse(body: &Value, token: &Value) -> Option<RelayPrices> {
    let group = token.pointer("/data/group").and_then(Value::as_str);
    let groups = body["group_ratio"].as_object();
    let group_ratio = match groups {
        None => 1.0,
        Some(groups) if groups.is_empty() => 1.0,
        Some(groups) if group.is_some_and(|name| !name.is_empty()) => {
            groups.get(group?)?.as_f64()?
        }
        Some(groups) if groups.len() == 1 => groups.values().next()?.as_f64()?,
        Some(groups) => groups.get("default")?.as_f64()?,
    };
    if !group_ratio.is_finite() || group_ratio <= 0.0 {
        return None;
    }

    let mut models = BTreeMap::new();
    for item in body["data"].as_array()? {
        let (Some(name), Some(ratio)) = (item["model_name"].as_str(), item["model_ratio"].as_f64())
        else {
            continue;
        };
        if item["quota_type"].as_i64() != Some(0)
            || ratio <= 0.0
            || item["billing_expr"]
                .as_str()
                .is_some_and(|script| !script.is_empty())
        {
            continue;
        }
        // In New API a model ratio of 1 means $2 per million input tokens.
        let input = 2.0 * ratio * group_ratio;
        let scale = |field: &str| input * item[field].as_f64().unwrap_or(1.0);
        let rates = [
            input,
            scale("completion_ratio"),
            scale("cache_ratio"),
            scale("create_cache_ratio"),
        ];
        if rates.iter().all(|value| value.is_finite() && *value >= 0.0) {
            models.insert(name.to_owned(), rates);
        }
    }
    (!models.is_empty()).then_some(RelayPrices {
        group_ratio,
        models,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detected_group_prices_tokens_and_ambiguous_aliases_are_skipped() {
        let body = serde_json::json!({
            "group_ratio": { "default": 1.0, "team": 0.5 },
            "data": [
                { "model_name": "acme/a.1", "model_ratio": 3, "completion_ratio": 2, "cache_ratio": 0.1, "quota_type": 0 },
                { "model_name": "noise", "model_ratio": 3, "quota_type": 1 }
            ]
        });
        let prices = parse(&body, &serde_json::json!({"data": {"group":"team"}})).unwrap();
        let rate = prices.rate("a-1-20261125").unwrap();
        assert_eq!(rate[0], 3.0);
        assert_eq!(rate[1], 6.0);
        assert_eq!(prices.count(), 1);
    }
}
