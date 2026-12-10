//! Alternative renderings of a finished compact JSON document (FR-OUT-1, FR-OUT-4).
//! The byte budget applies to the compact form; these are for humans.

use serde_json::Value;

/// Indent a compact JSON document produced by serde_json (two spaces).
/// Key order and values are unchanged.
pub fn pretty(json: &str) -> String {
    let mut out = String::with_capacity(json.len() * 2);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = json.chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                let close = if c == '{' { '}' } else { ']' };
                if chars.peek() == Some(&close) {
                    out.push(c);
                    out.push(close);
                    chars.next();
                } else {
                    out.push(c);
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            _ => out.push(c),
        }
    }
    out
}

/// One line per item, `kind` first, then `key=value` pairs; a header line and
/// footer lines for truncation, exclusions and warnings.
pub fn render_text(json: &str) -> String {
    let Ok(doc) = serde_json::from_str::<Value>(json) else {
        return json.to_string();
    };
    let mut out = String::new();
    let schema = doc["schema"].as_str().unwrap_or("rost");
    let items = doc["result"]["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let bytes = doc["size"]["bytes"].as_u64().unwrap_or(0);
    let tokens = doc["size"]["est_tokens"].as_u64().unwrap_or(0);
    out.push_str(&format!(
        "{schema}: {} items, {bytes} bytes as JSON (~{tokens} tokens, estimated)\n",
        items.len()
    ));
    for item in items {
        out.push_str(&item_line(item));
        out.push('\n');
    }
    if let Some(omitted) = doc["omitted"].as_u64() {
        out.push_str(&format!(
            "truncated: {omitted} more items omitted (raise --max-bytes or narrow the request)\n"
        ));
    } else if doc["truncated"].as_bool() == Some(true) {
        out.push_str("truncated: some items were shortened\n");
    }
    if let Some(n) = doc["redacted"].as_u64() {
        out.push_str(&format!(
            "redacted: {n} secrets replaced by «redacted:kind»\n"
        ));
    }
    if let Some(excluded) = doc["excluded"].as_object() {
        let parts: Vec<String> = excluded.iter().map(|(k, v)| format!("{k}={v}")).collect();
        out.push_str(&format!("excluded: {}\n", parts.join(" ")));
    }
    for w in doc["warnings"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        out.push_str(&format!("warning: {}\n", item_line(w)));
    }
    out
}

fn item_line(item: &Value) -> String {
    let Some(map) = item.as_object() else {
        return item.to_string();
    };
    let mut parts = Vec::new();
    if let Some(kind) = map.get("kind").and_then(Value::as_str) {
        parts.push(format!("{kind:<10}"));
    }
    for (key, value) in map.iter().filter(|(k, _)| k.as_str() != "kind") {
        parts.push(format!("{key}={}", text_value(value)));
    }
    parts.join(" ").trim_end().to_string()
}

fn text_value(v: &Value) -> String {
    match v {
        Value::String(s) if is_plain(s) => s.clone(),
        Value::Array(list)
            if list
                .iter()
                .all(|x| x.as_str().is_some_and(is_plain) || x.is_number()) =>
        {
            list.iter().map(text_value).collect::<Vec<_>>().join(",")
        }
        other => other.to_string(),
    }
}

/// Strings that can be printed without quotes and still split unambiguously.
fn is_plain(s: &str) -> bool {
    !s.is_empty() && !s.contains([' ', '=', '"', ',', '\n', '\t'])
}

/// Top-level members of a JSON object, in document order.
struct Members(Vec<(String, Box<serde_json::value::RawValue>)>);

impl<'de> serde::Deserialize<'de> for Members {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Members, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = Members;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Members, A::Error> {
                let mut members = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    members.push(entry);
                }
                Ok(Members(members))
            }
        }
        d.deserialize_map(Visit)
    }
}

/// `--format jsonl`: line 1 holds every top-level field except `result`, then
/// one line per item. Each line is compact JSON. Limits and `size` describe
/// the compact JSON document, as with `--pretty`. Input that is not an
/// envelope (an error document) is returned unchanged, on one line.
pub fn render_jsonl(json: &str) -> String {
    let Ok(Members(members)) = serde_json::from_str::<Members>(json) else {
        return json.to_string();
    };
    let mut head = Vec::new();
    let mut items: Vec<Box<serde_json::value::RawValue>> = Vec::new();
    for (key, value) in members {
        if key == "result" {
            if let Ok(Members(inner)) = serde_json::from_str::<Members>(value.get())
                && let Some((_, raw)) = inner.into_iter().find(|(k, _)| k == "items")
                && let Ok(list) = serde_json::from_str(raw.get())
            {
                items = list;
            }
            continue;
        }
        let key = serde_json::to_string(&key).unwrap_or_default();
        head.push(format!("{key}:{}", value.get()));
    }
    let mut out = format!("{{{}}}", head.join(","));
    for item in items {
        out.push('\n');
        out.push_str(item.get());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_round_trips() {
        let compact = r#"{"a":[1,{"b":"x,{y}:\"z\""}],"c":{},"d":[]}"#;
        let p = pretty(compact);
        let back: Value = serde_json::from_str(&p).expect("valid JSON");
        assert_eq!(back, serde_json::from_str::<Value>(compact).expect("valid"));
        assert!(p.contains("\n  \"a\": [\n    1,"));
        assert!(p.contains("\"c\": {}"));
    }

    #[test]
    fn text_lines() {
        let json = r#"{"schema":"rost.x/1","result":{"items":[{"kind":"doc","path":"README.md","bytes":10},{"kind":"framework","name":"nuxt","evidence":["a b","c"]}]},"truncated":true,"omitted":3,"size":{"bytes":100,"est_tokens":29},"excluded":{"sensitive":2}}"#;
        let text = render_text(json);
        assert!(text.starts_with("rost.x/1: 2 items, 100 bytes"));
        assert!(text.contains("doc        bytes=10 path=README.md"));
        assert!(text.contains(r#"evidence=["a b","c"]"#));
        assert!(text.contains("3 more items omitted"));
        assert!(text.contains("excluded: sensitive=2"));
    }
}
