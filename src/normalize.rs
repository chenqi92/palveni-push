use std::collections::HashMap;

use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventLevel {
    Info,
    Warn,
    Error,
    Critical,
}

impl EventLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Critical => "critical",
        }
    }

    pub fn from_loose(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "critical" | "fatal" | "p0" | "emergency" => Self::Critical,
            "error" | "err" | "fail" | "failed" | "firing" | "down" => Self::Error,
            "warn" | "warning" | "degraded" => Self::Warn,
            _ => Self::Info,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedEvent {
    pub title: String,
    pub body: String,
    pub source_label: String,
    pub level: EventLevel,
    pub url: Option<String>,
    pub event_type: String,
}

impl NormalizedEvent {
    /// Formats a clean Markdown representation for channels supporting Markdown
    /// (WeCom, DingTalk, Feishu, Telegram, etc.).
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        if !self.title.is_empty() {
            out.push_str("**");
            out.push_str(self.title.trim());
            out.push_str("**");
        }
        if !self.body.trim().is_empty() {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(self.body.trim());
        }
        if let Some(url) = &self.url
            && !url.trim().is_empty()
        {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str("[查看详情](");
            out.push_str(url.trim());
            out.push(')');
        }
        out
    }

    /// Formats clean plain text for SMS / Bark / WeChat ClawBot text items.
    pub fn to_plain_text(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if !self.title.trim().is_empty() {
            parts.push(self.title.trim());
        }
        if !self.body.trim().is_empty() {
            parts.push(self.body.trim());
        }
        if let Some(url) = &self.url
            && !url.trim().is_empty()
        {
            parts.push(url.trim());
        }
        parts.join("\n\n")
    }
}

/// Normalizes an inbound HTTP payload according to the source's `preset`
/// (`auto`, `moviepilot`, `nastool`, `qinglong`, `qbittorrent`, `uptime_kuma`,
/// `alertmanager`, `github`, `generic`).
pub fn normalize_inbound(
    preset: &str,
    fallback_source_name: &str,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    raw_body: &[u8],
) -> anyhow::Result<NormalizedEvent> {
    let content_type = headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    // Merge query parameters with form/JSON object if body is empty (e.g. GET / Bark style).
    if raw_body.iter().all(|b| b.is_ascii_whitespace()) {
        if query.is_empty() {
            anyhow::bail!("empty webhook payload");
        }
        let title = first_map_val(query, &["title", "subject", "headline", "name"])
            .unwrap_or_else(|| fallback_source_name.to_string());
        let body = first_map_val(
            query,
            &["body", "text", "message", "content", "desp", "msg"],
        )
        .unwrap_or_default();
        let url = first_map_val(query, &["url", "link"]);
        let level = query
            .get("level")
            .map(|s| EventLevel::from_loose(s))
            .unwrap_or(EventLevel::Info);
        let source_label = first_map_val(query, &["source", "group"])
            .unwrap_or_else(|| default_label_for_preset(preset, fallback_source_name));
        return Ok(NormalizedEvent {
            title,
            body,
            source_label,
            level,
            url,
            event_type: "query".to_string(),
        });
    }

    // Parse JSON or URL-encoded form or fallback to plain UTF-8 text.
    let parsed_json: Option<Value> = if content_type.contains("application/x-www-form-urlencoded") {
        serde_urlencoded::from_bytes::<HashMap<String, String>>(raw_body)
            .ok()
            .map(|map| {
                let obj = map
                    .into_iter()
                    .map(|(k, v)| (k, Value::String(v)))
                    .collect();
                Value::Object(obj)
            })
    } else {
        serde_json::from_slice::<Value>(raw_body).ok()
    };

    let Some(json) = parsed_json else {
        let plain = String::from_utf8_lossy(raw_body).trim().to_string();
        if plain.is_empty() {
            anyhow::bail!("empty text payload");
        }
        let mut lines = plain.lines();
        let first_line = lines.next().unwrap_or(fallback_source_name).trim();
        let rest: String = lines.collect::<Vec<_>>().join("\n").trim().to_string();
        let (title, body) = if rest.is_empty() && first_line.chars().count() > 64 {
            (fallback_source_name.to_string(), plain)
        } else {
            (first_line.to_string(), rest)
        };
        return Ok(NormalizedEvent {
            title,
            body,
            source_label: default_label_for_preset(preset, fallback_source_name),
            level: EventLevel::Info,
            url: None,
            event_type: "text".to_string(),
        });
    };

    let effective_preset = detect_preset(preset, headers, &json);
    match effective_preset {
        "github" => normalize_github(fallback_source_name, headers, &json),
        "uptime_kuma" => Ok(normalize_uptime_kuma(fallback_source_name, &json)),
        "alertmanager" => Ok(normalize_alertmanager(fallback_source_name, &json)),
        "moviepilot" => Ok(normalize_nas_media(
            "MoviePilot",
            fallback_source_name,
            &json,
        )),
        "nastool" => Ok(normalize_nas_media("NASTool", fallback_source_name, &json)),
        "qinglong" => Ok(normalize_qinglong(fallback_source_name, &json)),
        "qbittorrent" => Ok(normalize_qbittorrent(fallback_source_name, &json)),
        _ => Ok(normalize_generic(
            preset,
            fallback_source_name,
            query,
            &json,
        )),
    }
}

fn detect_preset<'a>(preset: &'a str, headers: &HeaderMap, json: &Value) -> &'a str {
    let p = preset.trim();
    if !p.is_empty() && p != "auto" {
        return p;
    }
    if headers.contains_key("x-github-event") || headers.contains_key("x-gitea-event") {
        return "github";
    }
    if json.get("heartbeat").is_some() && json.get("monitor").is_some() {
        return "uptime_kuma";
    }
    if json.get("alerts").and_then(Value::as_array).is_some()
        && (json.get("commonLabels").is_some() || json.get("receiver").is_some())
    {
        return "alertmanager";
    }
    "generic"
}

fn default_label_for_preset(preset: &str, fallback: &str) -> String {
    if !fallback.trim().is_empty() {
        return fallback.trim().to_string();
    }
    match preset {
        "moviepilot" => "MoviePilot".to_string(),
        "nastool" => "NASTool".to_string(),
        "qinglong" => "青龙面板".to_string(),
        "qbittorrent" => "qBittorrent".to_string(),
        "uptime_kuma" => "Uptime Kuma".to_string(),
        "alertmanager" => "Alertmanager".to_string(),
        "github" => "GitHub".to_string(),
        _ => "Webhook".to_string(),
    }
}

fn normalize_nas_media(default_brand: &str, fallback: &str, json: &Value) -> NormalizedEvent {
    let nested = extract_nested_bot_payload(json);
    let title = first_json_str(json, &["title", "subject", "headline", "name"])
        .or_else(|| nested.as_ref().and_then(|(t, _, _)| t.clone()))
        .unwrap_or_else(|| format!("{default_brand} 通知"));
    let mut body = first_json_str(
        json,
        &["text", "body", "message", "content", "desp", "description"],
    )
    .or_else(|| nested.as_ref().map(|(_, b, _)| b.clone()))
    .unwrap_or_default();
    let mut url = first_json_str(json, &["link", "url", "jump_url"])
        .or_else(|| nested.and_then(|(_, _, u)| u));
    if body.is_empty()
        && let Some(medias) = json.get("medias").and_then(Value::as_array)
    {
        let mut lines = Vec::new();
        for (idx, item) in medias.iter().take(12).enumerate() {
            let m_title = first_json_str(item, &["title", "name"]).unwrap_or_default();
            if m_title.is_empty() {
                continue;
            }
            let m_type = first_json_str(item, &["type"]).unwrap_or_default();
            let m_vote = first_json_str(item, &["vote"]).unwrap_or_default();
            if url.is_none() {
                url = first_json_str(item, &["url", "link"]);
            }
            let mut meta = Vec::new();
            if !m_type.is_empty() {
                meta.push(m_type);
            }
            if !m_vote.is_empty() {
                meta.push(m_vote);
            }
            if meta.is_empty() {
                lines.push(format!("{}. {m_title}", idx + 1));
            } else {
                lines.push(format!("{}. {m_title} ({})", idx + 1, meta.join(" · ")));
            }
        }
        body = lines.join("\n");
    }
    let category = first_json_str(json, &["type", "category", "event"])
        .unwrap_or_else(|| "notify".to_string());
    let source_label = first_json_str(json, &["source"]).unwrap_or_else(|| {
        if fallback.trim().is_empty() {
            default_brand.to_string()
        } else {
            fallback.to_string()
        }
    });
    let combined = format!("{title} {body}");
    let level =
        if combined.contains("失败") || combined.contains("错误") || combined.contains("异常")
        {
            EventLevel::Error
        } else if combined.contains("警告") || combined.contains("限速") {
            EventLevel::Warn
        } else {
            EventLevel::Info
        };
    NormalizedEvent {
        title,
        body,
        source_label,
        level,
        url,
        event_type: category,
    }
}

/// Extracts title, clean body, and trailing detail link from DingTalk / WeCom / Feishu
/// bot-webhook JSON payloads (e.g. MoviePilot v3 native DingTalk webhook notifications).
fn extract_nested_bot_payload(json: &Value) -> Option<(Option<String>, String, Option<String>)> {
    if let Some(md) = json.get("markdown").and_then(Value::as_object) {
        let title = md
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let raw_text = md
            .get("text")
            .or_else(|| md.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let (clean_body, link) = clean_dingtalk_markdown(title.as_deref(), raw_text);
        if title.is_some() || !clean_body.is_empty() {
            return Some((title, clean_body, link));
        }
    }
    if let Some(txt) = json.get("text").and_then(Value::as_object)
        && let Some(c) = txt.get("content").and_then(Value::as_str)
    {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            let mut lines = trimmed.lines();
            let first = lines.next().unwrap_or("").trim().to_string();
            let rest = lines.collect::<Vec<_>>().join("\n").trim().to_string();
            return Some((Some(first), rest, None));
        }
    }
    if let Some(cnt) = json.get("content").and_then(Value::as_object)
        && let Some(c) = cnt.get("text").and_then(Value::as_str)
    {
        let trimmed = c.trim();
        if !trimmed.is_empty() {
            return Some((None, trimmed.to_string(), None));
        }
    }
    None
}

fn clean_dingtalk_markdown(title: Option<&str>, raw_text: &str) -> (String, Option<String>) {
    let mut lines: Vec<&str> = raw_text.lines().collect();
    if let Some(first) = lines.first().map(|l| l.trim())
        && let Some(heading) = first.strip_prefix("### ")
    {
        let heading = heading.trim();
        if title.is_none_or(|t| heading == t || heading.starts_with(t)) {
            lines.remove(0);
        }
    }
    let mut extracted_link: Option<String> = None;
    if let Some(last) = lines.last().map(|l| l.trim())
        && let Some(rest) = last.strip_prefix("[查看详情](")
        && let Some(url) = rest.strip_suffix(')')
        && (url.starts_with("http://") || url.starts_with("https://"))
    {
        extracted_link = Some(url.to_string());
        lines.pop();
    }
    let body = lines.join("\n").trim().to_string();
    (body, extracted_link)
}

fn normalize_qinglong(fallback: &str, json: &Value) -> NormalizedEvent {
    let title = first_json_str(json, &["title", "subject", "name"])
        .unwrap_or_else(|| "青龙任务通知".to_string());
    let body =
        first_json_str(json, &["content", "desp", "text", "body", "message"]).unwrap_or_default();
    let level = if title.contains("失败") || body.contains("失败") || body.contains("Error") {
        EventLevel::Error
    } else {
        EventLevel::Info
    };
    NormalizedEvent {
        title,
        body,
        source_label: if fallback.trim().is_empty() {
            "青龙面板".to_string()
        } else {
            fallback.to_string()
        },
        level,
        url: first_json_str(json, &["url"]),
        event_type: "task".to_string(),
    }
}

fn normalize_qbittorrent(fallback: &str, json: &Value) -> NormalizedEvent {
    let name = first_json_str(json, &["name", "torrent_name", "title"])
        .unwrap_or_else(|| "下载任务完成".to_string());
    let title = first_json_str(json, &["title"]).unwrap_or_else(|| format!("下载完成：{name}"));
    let mut lines = Vec::new();
    if let Some(body) = first_json_str(json, &["body", "text", "message"]) {
        lines.push(body);
    } else {
        lines.push(format!("种子：{name}"));
        if let Some(cat) = first_json_str(json, &["category"]) {
            lines.push(format!("分类：{cat}"));
        }
        if let Some(size) = first_json_str(json, &["size"]) {
            lines.push(format!("大小：{size}"));
        }
        if let Some(path) = first_json_str(json, &["save_path", "path"]) {
            lines.push(format!("路径：{path}"));
        }
    }
    NormalizedEvent {
        title,
        body: lines.join("\n"),
        source_label: if fallback.trim().is_empty() {
            "qBittorrent".to_string()
        } else {
            fallback.to_string()
        },
        level: EventLevel::Info,
        url: None,
        event_type: "torrent_finished".to_string(),
    }
}

fn normalize_uptime_kuma(fallback: &str, json: &Value) -> NormalizedEvent {
    let monitor_name = json
        .pointer("/monitor/name")
        .and_then(Value::as_str)
        .unwrap_or("Monitor");
    let status_num = json
        .pointer("/heartbeat/status")
        .and_then(Value::as_i64)
        .unwrap_or(1);
    let is_up = status_num == 1;
    let status_word = if is_up {
        "恢复正常 (UP)"
    } else {
        "服务异常 (DOWN)"
    };
    let msg = json
        .pointer("/heartbeat/msg")
        .and_then(Value::as_str)
        .or_else(|| json.get("msg").and_then(Value::as_str))
        .unwrap_or("");
    let url = json
        .pointer("/monitor/url")
        .and_then(Value::as_str)
        .map(str::to_string);
    NormalizedEvent {
        title: format!("[{monitor_name}] {status_word}"),
        body: msg.to_string(),
        source_label: if fallback.trim().is_empty() {
            "Uptime Kuma".to_string()
        } else {
            fallback.to_string()
        },
        level: if is_up {
            EventLevel::Info
        } else {
            EventLevel::Error
        },
        url,
        event_type: if is_up { "monitor_up" } else { "monitor_down" }.to_string(),
    }
}

fn normalize_alertmanager(fallback: &str, json: &Value) -> NormalizedEvent {
    let status = first_json_str(json, &["status"]).unwrap_or_else(|| "firing".to_string());
    let alertname = json
        .pointer("/commonLabels/alertname")
        .and_then(Value::as_str)
        .or_else(|| json.get("title").and_then(Value::as_str))
        .unwrap_or("Alert");
    let severity = json
        .pointer("/commonLabels/severity")
        .and_then(Value::as_str)
        .unwrap_or(if status == "firing" { "error" } else { "info" });
    let summary = json
        .pointer("/commonAnnotations/summary")
        .and_then(Value::as_str)
        .or_else(|| {
            json.pointer("/commonAnnotations/description")
                .and_then(Value::as_str)
        })
        .or_else(|| json.get("message").and_then(Value::as_str))
        .unwrap_or("");
    let count = json
        .get("alerts")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(1);
    NormalizedEvent {
        title: format!(
            "[{}] {} ({})",
            status.to_ascii_uppercase(),
            alertname,
            count
        ),
        body: summary.to_string(),
        source_label: if fallback.trim().is_empty() {
            "Alertmanager".to_string()
        } else {
            fallback.to_string()
        },
        level: if status == "resolved" {
            EventLevel::Info
        } else {
            EventLevel::from_loose(severity)
        },
        url: first_json_str(json, &["externalURL", "ruleUrl"]),
        event_type: format!("alert_{status}"),
    }
}

fn normalize_github(
    fallback: &str,
    headers: &HeaderMap,
    json: &Value,
) -> anyhow::Result<NormalizedEvent> {
    let event = headers
        .get("x-github-event")
        .or_else(|| headers.get("x-gitea-event"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("push");
    let repo = json
        .pointer("/repository/full_name")
        .and_then(Value::as_str)
        .unwrap_or("repository");
    let sender = json
        .pointer("/sender/login")
        .and_then(Value::as_str)
        .unwrap_or("someone");

    let (title, body, url, level) = match event {
        "ping" => (
            format!("[{repo}] Webhook 连通测试成功"),
            json.get("zen")
                .and_then(Value::as_str)
                .unwrap_or("GitHub webhook connected.")
                .to_string(),
            json.pointer("/repository/html_url")
                .and_then(Value::as_str)
                .map(str::to_string),
            EventLevel::Info,
        ),
        "release" => {
            let action =
                first_json_str(json, &["action"]).unwrap_or_else(|| "published".to_string());
            let tag = json
                .pointer("/release/tag_name")
                .and_then(Value::as_str)
                .unwrap_or("release");
            let notes = json
                .pointer("/release/body")
                .and_then(Value::as_str)
                .unwrap_or("");
            let link = json
                .pointer("/release/html_url")
                .and_then(Value::as_str)
                .map(str::to_string);
            (
                format!("[{repo}] Release {tag} ({action})"),
                notes.to_string(),
                link,
                EventLevel::Info,
            )
        }
        "issues" => {
            let action = first_json_str(json, &["action"]).unwrap_or_else(|| "opened".to_string());
            let num = json
                .pointer("/issue/number")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let ititle = json
                .pointer("/issue/title")
                .and_then(Value::as_str)
                .unwrap_or("");
            let ibody = json
                .pointer("/issue/body")
                .and_then(Value::as_str)
                .unwrap_or("");
            let link = json
                .pointer("/issue/html_url")
                .and_then(Value::as_str)
                .map(str::to_string);
            (
                format!("[{repo}] Issue #{num} {action}: {ititle}"),
                ibody.to_string(),
                link,
                EventLevel::Info,
            )
        }
        "pull_request" => {
            let action = first_json_str(json, &["action"]).unwrap_or_else(|| "opened".to_string());
            let num = json
                .pointer("/pull_request/number")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let ptitle = json
                .pointer("/pull_request/title")
                .and_then(Value::as_str)
                .unwrap_or("");
            let link = json
                .pointer("/pull_request/html_url")
                .and_then(Value::as_str)
                .map(str::to_string);
            (
                format!("[{repo}] PR #{num} {action} by {sender}"),
                ptitle.to_string(),
                link,
                EventLevel::Info,
            )
        }
        "workflow_run" => {
            let name = json
                .pointer("/workflow_run/name")
                .and_then(Value::as_str)
                .unwrap_or("CI");
            let conclusion = json
                .pointer("/workflow_run/conclusion")
                .and_then(Value::as_str)
                .unwrap_or("completed");
            let link = json
                .pointer("/workflow_run/html_url")
                .and_then(Value::as_str)
                .map(str::to_string);
            let lvl = if conclusion == "failure" {
                EventLevel::Error
            } else {
                EventLevel::Info
            };
            (
                format!("[{repo}] Workflow {name}: {conclusion}"),
                format!("Triggered by {sender}"),
                link,
                lvl,
            )
        }
        _ => {
            let branch = json
                .get("ref")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim_start_matches("refs/heads/");
            let commits = json
                .get("commits")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .take(5)
                        .filter_map(|c| c.get("message").and_then(Value::as_str))
                        .map(|m| format!("- {}", m.lines().next().unwrap_or("")))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            let link = first_json_str(json, &["compare"]).or_else(|| {
                json.pointer("/repository/html_url")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
            (
                format!("[{repo}:{branch}] {sender} pushed commits"),
                commits,
                link,
                EventLevel::Info,
            )
        }
    };

    Ok(NormalizedEvent {
        title,
        body,
        source_label: if fallback.trim().is_empty() {
            "GitHub".to_string()
        } else {
            fallback.to_string()
        },
        level,
        url,
        event_type: event.to_string(),
    })
}

fn normalize_generic(
    preset: &str,
    fallback: &str,
    query: &HashMap<String, String>,
    json: &Value,
) -> NormalizedEvent {
    let nested = extract_nested_bot_payload(json);
    let title = first_json_str(
        json,
        &["title", "subject", "headline", "summary", "event", "name"],
    )
    .or_else(|| nested.as_ref().and_then(|(t, _, _)| t.clone()))
    .or_else(|| first_map_val(query, &["title", "subject"]))
    .unwrap_or_else(|| default_label_for_preset(preset, fallback));

    let body = first_json_str(
        json,
        &[
            "body",
            "text",
            "message",
            "content",
            "desp",
            "markdown",
            "description",
            "msg",
            "detail",
        ],
    )
    .or_else(|| nested.as_ref().map(|(_, b, _)| b.clone()))
    .or_else(|| first_map_val(query, &["body", "text", "message"]))
    .unwrap_or_else(|| {
        if json.is_object()
            && (first_json_str(json, &["title", "subject", "headline"]).is_some()
                || nested.is_some())
        {
            String::new()
        } else {
            serde_json::to_string_pretty(json).unwrap_or_default()
        }
    });

    let source_label = first_json_str(json, &["source", "app", "service", "product"])
        .or_else(|| first_map_val(query, &["source"]))
        .unwrap_or_else(|| default_label_for_preset(preset, fallback));

    let level = first_json_str(json, &["level", "severity", "priority", "status"])
        .map(|s| EventLevel::from_loose(&s))
        .unwrap_or(EventLevel::Info);

    let url =
        first_json_str(json, &["url", "link", "href"]).or_else(|| nested.and_then(|(_, _, u)| u));
    let event_type = first_json_str(json, &["type", "event_type", "kind"])
        .unwrap_or_else(|| "webhook".to_string());

    NormalizedEvent {
        title,
        body,
        source_label,
        level,
        url,
        event_type,
    }
}

fn first_json_str(json: &Value, keys: &[&str]) -> Option<String> {
    let obj = json.as_object()?;
    for key in keys {
        if let Some(val) = obj.get(*key) {
            match val {
                Value::String(s) if !s.trim().is_empty() => return Some(s.trim().to_string()),
                Value::Number(n) => return Some(n.to_string()),
                _ => {}
            }
        }
    }
    None
}

fn first_map_val(map: &HashMap<String, String>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(v) = map.get(*key)
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_moviepilot_and_nastool_brush_payloads() {
        let mp_raw = r#"{
            "title": "MoviePilot 每日刷流统计",
            "text": "今日总上传: 312.8 GB\n今日总下载: 24.1 GB\n活跃站点: M-Team, HDSky",
            "type": "站点刷流"
        }"#
        .as_bytes();
        let ev = normalize_inbound(
            "moviepilot",
            "NAS 刷流",
            &HeaderMap::new(),
            &HashMap::new(),
            mp_raw,
        )
        .unwrap();
        assert_eq!(ev.title, "MoviePilot 每日刷流统计");
        assert!(ev.body.contains("312.8 GB"));
        assert_eq!(ev.source_label, "NAS 刷流");
        assert_eq!(ev.level, EventLevel::Info);

        let nt_raw =
            r#"{"title": "NASTool 刷流任务异常", "message": "站点连接超时，任务失败"}"#.as_bytes();
        let ev2 =
            normalize_inbound("nastool", "", &HeaderMap::new(), &HashMap::new(), nt_raw).unwrap();
        assert_eq!(ev2.source_label, "NASTool");
        assert_eq!(ev2.level, EventLevel::Error);

        // MoviePilot v3 native DingTalk webhook payload
        let mp_v3_dt = r####"{
            "msgtype": "markdown",
            "markdown": {
                "title": "【站点自动签到】完成",
                "text": "### 【站点自动签到】完成\n\nM-Team: 签到成功 (+150 魔力)\nHDSky: 已签到\n\n[查看详情](https://nas.example.com:3002)"
            }
        }"####
            .as_bytes();
        let ev3 = normalize_inbound(
            "moviepilot",
            "MoviePilot 刷流通知",
            &HeaderMap::new(),
            &HashMap::new(),
            mp_v3_dt,
        )
        .unwrap();
        assert_eq!(ev3.title, "【站点自动签到】完成");
        assert_eq!(ev3.body, "M-Team: 签到成功 (+150 魔力)\nHDSky: 已签到");
        assert_eq!(ev3.url.as_deref(), Some("https://nas.example.com:3002"));

        // NASTool send_list_msg payload
        let nt_list = r####"{
            "title": "NASTool 新增订阅资源",
            "medias": [
                {"title": "Severance S02 (2025)", "type": "电视剧", "vote": "8.9", "url": "https://tmdb.org/tv/95396"}
            ]
        }"####
            .as_bytes();
        let ev4 =
            normalize_inbound("nastool", "", &HeaderMap::new(), &HashMap::new(), nt_list).unwrap();
        assert_eq!(ev4.title, "NASTool 新增订阅资源");
        assert!(ev4.body.contains("1. Severance S02 (2025) (电视剧 · 8.9)"));
        assert_eq!(ev4.url.as_deref(), Some("https://tmdb.org/tv/95396"));
    }

    #[test]
    fn auto_detects_github_and_uptime_kuma() {
        let mut headers = HeaderMap::new();
        headers.insert("x-github-event", "release".parse().unwrap());
        let gh_raw = br#"{
            "action": "published",
            "repository": {"full_name": "chenqi92/palveni-push"},
            "release": {"tag_name": "v0.1.0", "body": "Initial release", "html_url": "https://github.com/chenqi92/palveni-push/releases/tag/v0.1.0"}
        }"#;
        let ev = normalize_inbound("auto", "", &headers, &HashMap::new(), gh_raw).unwrap();
        assert_eq!(
            ev.title,
            "[chenqi92/palveni-push] Release v0.1.0 (published)"
        );
        assert_eq!(ev.source_label, "GitHub");

        let uk_raw = br#"{
            "heartbeat": {"status": 0, "msg": "Connection refused"},
            "monitor": {"name": "NAS Jellyfin", "url": "https://media.example.com"}
        }"#;
        let ev_uk =
            normalize_inbound("auto", "", &HeaderMap::new(), &HashMap::new(), uk_raw).unwrap();
        assert!(ev_uk.title.contains("NAS Jellyfin"));
        assert_eq!(ev_uk.level, EventLevel::Error);
    }
}
