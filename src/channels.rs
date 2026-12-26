use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::clawbot::{CONTEXT_TOKEN_TTL_MS, send_ilink_text};
use crate::crypto::{
    clip_utf8_bytes, hmac_sha256_hex, parse_jotby_address, seal_jotby_message, sign_dingtalk,
    sign_feishu,
};
use crate::db::{ChannelRecord, Database, now_ms};
use crate::normalize::{EventLevel, NormalizedEvent};

pub const SUPPORTED_CHANNEL_KINDS: &[&str] = &[
    "jotby",
    "clawbot",
    "openclaw",
    "wecom_bot",
    "wecom_app",
    "dingtalk_bot",
    "feishu_bot",
    "telegram",
    "bark",
    "serverchan",
    "ntfy",
    "webhook",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendOutcome {
    pub ok: bool,
    pub latency_ms: i64,
    pub request_summary: Option<String>,
    pub response_summary: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Default)]
pub struct TokenCache {
    inner: Arc<Mutex<HashMap<String, (String, i64)>>>,
}

impl TokenCache {
    pub fn get(&self, key: &str) -> Option<String> {
        let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((tok, exp)) = map.get(key)
            && *exp > now_ms() + 60_000
        {
            return Some(tok.clone());
        }
        None
    }

    pub fn put(&self, key: String, token: String, ttl_secs: i64) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(key, (token, now_ms() + ttl_secs * 1000));
    }

    pub fn invalidate(&self, key: &str) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(key);
    }
}

pub fn validate_channel_config(kind: &str, cfg: &Value) -> anyhow::Result<()> {
    if !SUPPORTED_CHANNEL_KINDS.contains(&kind) {
        anyhow::bail!("unsupported channel kind `{kind}`");
    }
    let req_str = |key: &str| -> anyhow::Result<String> {
        let s = cfg
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("missing required field `{key}`"))?;
        Ok(s.to_string())
    };
    let check_url = |u: &str, label: &str| -> anyhow::Result<()> {
        let parsed =
            reqwest::Url::parse(u).map_err(|_| anyhow::anyhow!("invalid URL for `{label}`"))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            anyhow::bail!("`{label}` must start with http:// or https://");
        }
        Ok(())
    };

    match kind {
        "jotby" => {
            let addr = req_str("address")?;
            parse_jotby_address(&addr)?;
        }
        "clawbot" => {
            if let Some(base) = cfg.get("baseUrl").and_then(Value::as_str)
                && !base.trim().is_empty()
            {
                check_url(base.trim(), "baseUrl")?;
            }
        }
        "openclaw" => {
            let url = req_str("gatewayUrl")?;
            check_url(&url, "gatewayUrl")?;
            let _ = req_str("hookToken")?;
        }
        "wecom_bot" | "dingtalk_bot" | "feishu_bot" => {
            let url = req_str("webhookUrl")?;
            check_url(&url, "webhookUrl")?;
        }
        "wecom_app" => {
            let _ = req_str("corpid")?;
            let _ = req_str("corpsecret")?;
            let has_agent = cfg
                .get("agentid")
                .map(|v| match v {
                    Value::Number(n) => n.as_i64().unwrap_or(0) > 0,
                    Value::String(s) => s.trim().parse::<i64>().unwrap_or(0) > 0,
                    _ => false,
                })
                .unwrap_or(false);
            if !has_agent {
                anyhow::bail!("missing or invalid numeric `agentid`");
            }
            if let Some(base) = cfg.get("baseUrl").and_then(Value::as_str)
                && !base.trim().is_empty()
            {
                check_url(base.trim(), "baseUrl")?;
            }
        }
        "telegram" => {
            let _ = req_str("botToken")?;
            let _ = req_str("chatId")?;
            if let Some(base) = cfg.get("baseUrl").and_then(Value::as_str)
                && !base.trim().is_empty()
            {
                check_url(base.trim(), "baseUrl")?;
            }
        }
        "bark" => {
            let _ = req_str("deviceKey")?;
            if let Some(srv) = cfg.get("serverUrl").and_then(Value::as_str)
                && !srv.trim().is_empty()
            {
                check_url(srv.trim(), "serverUrl")?;
            }
        }
        "serverchan" => {
            let _ = req_str("sendKey")?;
            if let Some(base) = cfg.get("baseUrl").and_then(Value::as_str)
                && !base.trim().is_empty()
            {
                check_url(base.trim(), "baseUrl")?;
            }
        }
        "ntfy" => {
            let _ = req_str("topic")?;
            if let Some(srv) = cfg.get("serverUrl").and_then(Value::as_str)
                && !srv.trim().is_empty()
            {
                check_url(srv.trim(), "serverUrl")?;
            }
        }
        "webhook" => {
            let url = req_str("url")?;
            check_url(&url, "url")?;
        }
        _ => anyhow::bail!("unsupported channel kind `{kind}`"),
    }
    Ok(())
}

pub async fn deliver_to_channel(
    http: &reqwest::Client,
    db: &Database,
    tokens: &TokenCache,
    channel: &ChannelRecord,
    event: &NormalizedEvent,
) -> SendOutcome {
    let started = Instant::now();
    let res = match channel.kind.as_str() {
        "jotby" => send_jotby(http, &channel.config, event).await,
        "clawbot" => send_clawbot(http, db, channel, event).await,
        "openclaw" => send_openclaw(http, &channel.config, event).await,
        "wecom_bot" => send_wecom_bot(http, &channel.config, event).await,
        "wecom_app" => send_wecom_app(http, tokens, &channel.config, event).await,
        "dingtalk_bot" => send_dingtalk_bot(http, &channel.config, event).await,
        "feishu_bot" => send_feishu_bot(http, &channel.config, event).await,
        "telegram" => send_telegram(http, &channel.config, event).await,
        "bark" => send_bark(http, &channel.config, event).await,
        "serverchan" => send_serverchan(http, &channel.config, event).await,
        "ntfy" => send_ntfy(http, &channel.config, event).await,
        "webhook" => send_custom_webhook(http, &channel.config, event).await,
        other => Err(anyhow::anyhow!("unsupported channel kind `{other}`")),
    };
    let latency_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(0);
    match res {
        Ok((req_sum, resp_sum)) => SendOutcome {
            ok: true,
            latency_ms,
            request_summary: Some(req_sum),
            response_summary: Some(resp_sum),
            error: None,
        },
        Err(err) => SendOutcome {
            ok: false,
            latency_ms,
            request_summary: None,
            response_summary: None,
            error: Some(err.to_string()),
        },
    }
}

fn str_field<'a>(cfg: &'a Value, key: &str) -> &'a str {
    cfg.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
}

async fn send_jotby(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let address = str_field(cfg, "address");
    let source_override = str_field(cfg, "source");
    let source = if !source_override.is_empty() {
        source_override
    } else {
        &event.source_label
    };
    let mut body = event.body.clone();
    if let Some(url) = &event.url
        && !url.trim().is_empty()
        && !body.contains(url.trim())
    {
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str(url.trim());
    }
    let (post_url, sealed_box) =
        seal_jotby_message(address, &event.title, &body, source, now_ms())?;
    let redacted = redact_jotby_url(&post_url);
    let resp = http
        .post(&post_url)
        .timeout(Duration::from_secs(15))
        .json(&json!({ "box": sealed_box }))
        .send()
        .await?;
    let code = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !code.is_success() {
        anyhow::bail!(
            "JotBy relay rejected message (HTTP {}): {}",
            code.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    Ok((
        format!("POST {redacted} (sealed-v1)"),
        format!("HTTP {}", code.as_u16()),
    ))
}

async fn send_clawbot(
    http: &reqwest::Client,
    db: &Database,
    channel: &ChannelRecord,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let sess = db
        .get_clawbot_session(&channel.id)?
        .ok_or_else(|| anyhow::anyhow!("微信龙虾尚未扫码绑定"))?;
    let Some(bot_token) = sess.bot_token.as_deref() else {
        anyhow::bail!("微信龙虾未连接，请先在渠道页扫码登录");
    };
    if sess.status != "connected" {
        anyhow::bail!("微信龙虾会话状态为 `{}`，请重新扫码", sess.status);
    }
    let target_pref = str_field(&channel.config, "targetUserId");
    let recipient = db
        .lookup_clawbot_recipient(
            &channel.id,
            (!target_pref.is_empty()).then_some(target_pref),
        )?
        .ok_or_else(|| {
            anyhow::anyhow!(
                "尚未收到任何微信用户的消息；首次扫码后请在微信里给龙虾发任意一条消息以激活推送令牌"
            )
        })?;

    let rem_ms = recipient.last_inbound_at + CONTEXT_TOKEN_TTL_MS - now_ms();
    if rem_ms <= 0 {
        let who = recipient.nickname.as_deref().unwrap_or(&recipient.user_id);
        anyhow::bail!("用户 `{who}` 的推送令牌已超过 24 小时未续期，请在微信向龙虾发一条消息激活");
    }

    let base = {
        let custom = str_field(&channel.config, "baseUrl");
        if !custom.is_empty() {
            custom.to_string()
        } else {
            sess.base_url
        }
    };

    let r = send_ilink_text(
        http,
        &base,
        bot_token,
        &recipient.user_id,
        sess.bot_user_id.as_deref(),
        &recipient.context_token,
        &clip_utf8_bytes(&event.to_plain_text(), 3800),
    )
    .await?;

    if r.http_status >= 400 {
        anyhow::bail!(
            "iLink HTTP {}: {}",
            r.http_status,
            clip_utf8_bytes(&r.raw_text, 200)
        );
    }
    if r.ret == Some(-14) {
        let _ = db.update_clawbot_poll(
            &channel.id,
            None,
            None,
            None,
            Some("会话已失效 (-14)，请重新扫码"),
            true,
        );
        anyhow::bail!("微信龙虾会话已失效 (ret=-14)，请重新扫码");
    }
    if let Some(ret) = r.ret
        && ret != 0
    {
        anyhow::bail!(
            "iLink ret={ret} {}",
            r.errmsg
                .unwrap_or_else(|| clip_utf8_bytes(&r.raw_text, 160))
        );
    }
    let who = recipient.nickname.as_deref().unwrap_or(&recipient.user_id);
    Ok((
        format!("POST /ilink/bot/sendmessage -> {who}"),
        format!(
            "HTTP {} msg_id={}",
            r.http_status,
            r.msg_id.unwrap_or_else(|| "ok".to_string())
        ),
    ))
}

async fn send_openclaw(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let base = str_field(cfg, "gatewayUrl").trim_end_matches('/');
    let token = str_field(cfg, "hookToken");
    let agent_id = {
        let s = str_field(cfg, "agentId");
        if s.is_empty() { "main" } else { s }
    };
    let target_channel = {
        let s = str_field(cfg, "targetChannel");
        if s.is_empty() { "openclaw-weixin" } else { s }
    };
    let target_to = str_field(cfg, "targetTo");
    let endpoint = if base.ends_with("/hooks/agent") {
        base.to_string()
    } else {
        format!("{base}/hooks/agent")
    };

    let mut payload = json!({
        "name": clip_utf8_bytes(&event.title, 200),
        "agentId": agent_id,
        "message": clip_utf8_bytes(&event.to_plain_text(), 3800),
        "deliver": true,
        "channel": target_channel,
    });
    if !target_to.is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("to".to_string(), Value::String(target_to.to_string()));
    }

    let resp = http
        .post(&endpoint)
        .bearer_auth(token)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await?;
    let code = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !code.is_success() {
        anyhow::bail!(
            "OpenClaw HTTP {}: {}",
            code.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    Ok((
        format!("POST {endpoint} ({target_channel})"),
        format!("HTTP {} {}", code.as_u16(), clip_utf8_bytes(&text, 160)),
    ))
}

async fn send_wecom_bot(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let url = str_field(cfg, "webhookUrl");
    let msg_type = {
        let t = str_field(cfg, "msgType");
        if t == "text" { "text" } else { "markdown" }
    };
    let payload = if msg_type == "text" {
        json!({
            "msgtype": "text",
            "text": { "content": clip_utf8_bytes(&event.to_plain_text(), 2000) }
        })
    } else {
        json!({
            "msgtype": "markdown",
            "markdown": { "content": clip_utf8_bytes(&event.to_markdown(), 4000) }
        })
    };

    let resp = http
        .post(url)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await?;
    let code = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !code.is_success() {
        anyhow::bail!(
            "WeCom HTTP {}: {}",
            code.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    if let Ok(v) = serde_json::from_str::<Value>(&text)
        && let Some(errcode) = v.get("errcode").and_then(Value::as_i64)
        && errcode != 0
    {
        let errmsg = v.get("errmsg").and_then(Value::as_str).unwrap_or("");
        anyhow::bail!("WeCom errcode={errcode} {errmsg}");
    }
    Ok((
        format!("POST WeCom Bot ({msg_type})"),
        format!("HTTP {} {}", code.as_u16(), clip_utf8_bytes(&text, 160)),
    ))
}

async fn send_wecom_app(
    http: &reqwest::Client,
    tokens: &TokenCache,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let base = {
        let b = str_field(cfg, "baseUrl").trim_end_matches('/');
        if b.is_empty() {
            "https://qyapi.weixin.qq.com"
        } else {
            b
        }
    };
    let corpid = str_field(cfg, "corpid");
    let corpsecret = str_field(cfg, "corpsecret");
    let agentid = cfg
        .get("agentid")
        .and_then(|v| match v {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.trim().parse::<i64>().ok(),
            _ => None,
        })
        .unwrap_or(0);
    let touser = {
        let u = str_field(cfg, "toUser");
        if u.is_empty() { "@all" } else { u }
    };
    let msg_type = {
        let t = str_field(cfg, "msgType");
        if t == "text" { "text" } else { "markdown" }
    };

    let cache_key = format!("{base}|{corpid}|{corpsecret}");
    for attempt in 0..2 {
        let access_token = if let Some(cached) = tokens.get(&cache_key) {
            cached
        } else {
            let tok_url = format!("{base}/cgi-bin/gettoken");
            let r = http
                .get(&tok_url)
                .query(&[("corpid", corpid), ("corpsecret", corpsecret)])
                .timeout(Duration::from_secs(12))
                .send()
                .await?;
            let body: Value = r.json().await?;
            let errcode = body.get("errcode").and_then(Value::as_i64).unwrap_or(-1);
            if errcode != 0 {
                let errmsg = body.get("errmsg").and_then(Value::as_str).unwrap_or("");
                anyhow::bail!("WeCom gettoken errcode={errcode} {errmsg}");
            }
            let tok = body
                .get("access_token")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("WeCom gettoken missing access_token"))?
                .to_string();
            let expires = body
                .get("expires_in")
                .and_then(Value::as_i64)
                .unwrap_or(7200);
            tokens.put(cache_key.clone(), tok.clone(), expires);
            tok
        };

        let content = if msg_type == "text" {
            clip_utf8_bytes(&event.to_plain_text(), 2000)
        } else {
            clip_utf8_bytes(&event.to_markdown(), 2000)
        };
        let payload = json!({
            "touser": touser,
            "msgtype": msg_type,
            "agentid": agentid,
            msg_type: { "content": content }
        });

        let send_url = format!("{base}/cgi-bin/message/send");
        let resp = http
            .post(&send_url)
            .query(&[("access_token", access_token.as_str())])
            .timeout(Duration::from_secs(15))
            .json(&payload)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            anyhow::bail!(
                "WeCom App HTTP {}: {}",
                status.as_u16(),
                clip_utf8_bytes(&text, 200)
            );
        }
        if let Ok(v) = serde_json::from_str::<Value>(&text)
            && let Some(errcode) = v.get("errcode").and_then(Value::as_i64)
            && errcode != 0
        {
            if matches!(errcode, 40014 | 42001) && attempt == 0 {
                tokens.invalidate(&cache_key);
                continue;
            }
            let errmsg = v.get("errmsg").and_then(Value::as_str).unwrap_or("");
            anyhow::bail!("WeCom App errcode={errcode} {errmsg}");
        }
        return Ok((
            format!("POST WeCom App agentid={agentid} -> {touser}"),
            format!("HTTP {} {}", status.as_u16(), clip_utf8_bytes(&text, 160)),
        ));
    }
    anyhow::bail!("WeCom App token refresh retry exhausted")
}

async fn send_dingtalk_bot(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let base_url = str_field(cfg, "webhookUrl");
    let sign_secret = str_field(cfg, "signSecret");
    let msg_type = {
        let t = str_field(cfg, "msgType");
        if t == "text" { "text" } else { "markdown" }
    };

    let mut req = http.post(base_url).timeout(Duration::from_secs(15));
    if !sign_secret.is_empty() {
        let ts = now_ms();
        let sig = sign_dingtalk(sign_secret, ts);
        req = req.query(&[("timestamp", ts.to_string()), ("sign", sig)]);
    }

    let payload = if msg_type == "text" {
        json!({
            "msgtype": "text",
            "text": { "content": clip_utf8_bytes(&event.to_plain_text(), 4800) }
        })
    } else {
        let title = if event.title.trim().is_empty() {
            "通知"
        } else {
            event.title.trim()
        };
        json!({
            "msgtype": "markdown",
            "markdown": {
                "title": clip_utf8_bytes(title, 120),
                "text": clip_utf8_bytes(&event.to_markdown(), 4800)
            }
        })
    };

    let resp = req.json(&payload).send().await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "DingTalk HTTP {}: {}",
            status.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    if let Ok(v) = serde_json::from_str::<Value>(&text)
        && let Some(errcode) = v.get("errcode").and_then(Value::as_i64)
        && errcode != 0
    {
        let errmsg = v.get("errmsg").and_then(Value::as_str).unwrap_or("");
        anyhow::bail!("DingTalk errcode={errcode} {errmsg}");
    }
    Ok((
        format!("POST DingTalk Bot ({msg_type})"),
        format!("HTTP {} {}", status.as_u16(), clip_utf8_bytes(&text, 160)),
    ))
}

async fn send_feishu_bot(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let url = str_field(cfg, "webhookUrl");
    let sign_secret = str_field(cfg, "signSecret");
    let msg_type = {
        let t = str_field(cfg, "msgType");
        if t == "text" { "text" } else { "interactive" }
    };

    let mut payload = if msg_type == "text" {
        json!({
            "msg_type": "text",
            "content": { "text": clip_utf8_bytes(&event.to_plain_text(), 8000) }
        })
    } else {
        let template = match event.level {
            EventLevel::Info => "blue",
            EventLevel::Warn => "yellow",
            EventLevel::Error | EventLevel::Critical => "red",
        };
        let card_body = if event.body.trim().is_empty() {
            clip_utf8_bytes(&event.title, 8000)
        } else {
            clip_utf8_bytes(&event.body, 8000)
        };
        let mut elements = vec![json!({
            "tag": "div",
            "text": {
                "tag": "lark_md",
                "content": card_body
            }
        })];
        if let Some(link) = &event.url
            && !link.trim().is_empty()
        {
            elements.push(json!({
                "tag": "action",
                "actions": [{
                    "tag": "button",
                    "text": { "tag": "plain_text", "content": "查看详情" },
                    "type": "primary",
                    "url": link.trim()
                }]
            }));
        }
        json!({
            "msg_type": "interactive",
            "card": {
                "config": { "wide_screen_mode": true },
                "header": {
                    "template": template,
                    "title": {
                        "tag": "plain_text",
                        "content": clip_utf8_bytes(&event.title, 120)
                    }
                },
                "elements": elements
            }
        })
    };

    if !sign_secret.is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        let ts_sec = now_ms() / 1000;
        obj.insert("timestamp".to_string(), Value::String(ts_sec.to_string()));
        obj.insert(
            "sign".to_string(),
            Value::String(sign_feishu(sign_secret, ts_sec)),
        );
    }

    let resp = http
        .post(url)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "Feishu HTTP {}: {}",
            status.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    if let Ok(v) = serde_json::from_str::<Value>(&text)
        && let Some(code) = v.get("code").and_then(Value::as_i64)
        && code != 0
    {
        let msg = v.get("msg").and_then(Value::as_str).unwrap_or("");
        anyhow::bail!("Feishu code={code} {msg}");
    }
    Ok((
        format!("POST Feishu Bot ({msg_type})"),
        format!("HTTP {} {}", status.as_u16(), clip_utf8_bytes(&text, 160)),
    ))
}

async fn send_telegram(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let base = {
        let b = str_field(cfg, "baseUrl").trim_end_matches('/');
        if b.is_empty() {
            "https://api.telegram.org"
        } else {
            b
        }
    };
    let bot_token = str_field(cfg, "botToken");
    let chat_id = str_field(cfg, "chatId");
    let endpoint = format!("{base}/bot{bot_token}/sendMessage");
    let html = format_telegram_html(event);
    let mut payload = json!({
        "chat_id": chat_id,
        "text": html,
        "parse_mode": "HTML",
        "disable_web_page_preview": true,
    });
    if let Some(tid) = cfg.get("threadId").and_then(|v| match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }) && tid > 0
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("message_thread_id".to_string(), json!(tid));
    }

    let resp = http
        .post(&endpoint)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "Telegram HTTP {}: {}",
            status.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    if let Ok(v) = serde_json::from_str::<Value>(&text)
        && v.get("ok").and_then(Value::as_bool) == Some(false)
    {
        let desc = v.get("description").and_then(Value::as_str).unwrap_or("");
        anyhow::bail!("Telegram rejected message: {desc}");
    }
    Ok((
        format!("POST Telegram sendMessage -> {chat_id}"),
        format!("HTTP {}", status.as_u16()),
    ))
}

fn format_telegram_html(event: &NormalizedEvent) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut out = String::new();
    let clipped_title = clip_utf8_bytes(event.title.trim(), 240);
    let clipped_body = clip_utf8_bytes(event.body.trim(), 3200);
    if !clipped_title.is_empty() {
        out.push_str("<b>");
        out.push_str(&esc(&clipped_title));
        out.push_str("</b>");
    }
    if !clipped_body.is_empty() {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&esc(&clipped_body));
    }
    if let Some(u) = &event.url
        && !u.trim().is_empty()
    {
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&esc(u.trim()));
    }
    out
}

async fn send_bark(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let base = {
        let b = str_field(cfg, "serverUrl").trim_end_matches('/');
        if b.is_empty() {
            "https://api.day.app"
        } else {
            b
        }
    };
    let device_key = str_field(cfg, "deviceKey");
    let group = {
        let g = str_field(cfg, "group");
        if g.is_empty() { &event.source_label } else { g }
    };
    let endpoint = format!("{base}/push");
    let mut payload = json!({
        "device_key": device_key,
        "title": clip_utf8_bytes(&event.title, 200),
        "body": if event.body.trim().is_empty() {
            clip_utf8_bytes(&event.title, 3000)
        } else {
            clip_utf8_bytes(&event.body, 3000)
        },
        "group": clip_utf8_bytes(group, 64),
    });
    if let Some(u) = &event.url
        && !u.trim().is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("url".to_string(), Value::String(u.trim().to_string()));
    }
    let sound = str_field(cfg, "sound");
    if !sound.is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("sound".to_string(), Value::String(sound.to_string()));
    }

    let resp = http
        .post(&endpoint)
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "Bark HTTP {}: {}",
            status.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    if let Ok(v) = serde_json::from_str::<Value>(&text)
        && let Some(code) = v.get("code").and_then(Value::as_i64)
        && code != 200
    {
        let msg = v.get("message").and_then(Value::as_str).unwrap_or("");
        anyhow::bail!("Bark code={code} {msg}");
    }
    Ok((
        format!("POST {base}/push"),
        format!("HTTP {}", status.as_u16()),
    ))
}

fn resolve_serverchan_endpoint(send_key: &str, custom_base: &str) -> String {
    let custom_base = custom_base.trim_end_matches('/');
    if !custom_base.is_empty() {
        format!("{custom_base}/{send_key}.send")
    } else if let Some(rest) = send_key.strip_prefix("sctp")
        && let Some((uid, _)) = rest.split_once('t')
        && !uid.is_empty()
        && uid.chars().all(|c| c.is_ascii_digit())
    {
        format!("https://{uid}.push.ft07.com/send/{send_key}.send")
    } else {
        format!("https://sctapi.ftqq.com/{send_key}.send")
    }
}

async fn send_serverchan(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let send_key = str_field(cfg, "sendKey");
    let endpoint = resolve_serverchan_endpoint(send_key, str_field(cfg, "baseUrl"));

    let resp = http
        .post(&endpoint)
        .timeout(Duration::from_secs(15))
        .json(&json!({
            "title": clip_utf8_bytes(&event.title, 96),
            "desp": clip_utf8_bytes(&event.to_markdown(), 30_000),
        }))
        .send()
        .await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "ServerChan HTTP {}: {}",
            status.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    if let Ok(v) = serde_json::from_str::<Value>(&text)
        && let Some(code) = v.get("code").and_then(Value::as_i64)
        && code != 0
    {
        let msg = v.get("message").and_then(Value::as_str).unwrap_or("");
        anyhow::bail!("ServerChan code={code} {msg}");
    }
    Ok((
        "POST ServerChan (.send)".to_string(),
        format!("HTTP {}", status.as_u16()),
    ))
}

async fn send_ntfy(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let base = {
        let b = str_field(cfg, "serverUrl").trim_end_matches('/');
        if b.is_empty() { "https://ntfy.sh" } else { b }
    };
    let topic = str_field(cfg, "topic");
    let token = str_field(cfg, "token");
    let priority = match event.level {
        EventLevel::Critical => 5,
        EventLevel::Error => 4,
        EventLevel::Warn => 3,
        EventLevel::Info => 3,
    };

    let mut payload = json!({
        "topic": topic,
        "title": clip_utf8_bytes(&event.title, 240),
        "message": if event.body.trim().is_empty() {
            clip_utf8_bytes(&event.title, 3500)
        } else {
            clip_utf8_bytes(&event.body, 3500)
        },
        "priority": priority,
    });
    if let Some(u) = &event.url
        && !u.trim().is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("click".to_string(), Value::String(u.trim().to_string()));
    }

    let mut req = http.post(base).timeout(Duration::from_secs(15));
    if !token.is_empty() {
        req = req.bearer_auth(token);
    }
    let resp = req.json(&payload).send().await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "ntfy HTTP {}: {}",
            status.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    Ok((
        format!("POST {base} (topic={topic})"),
        format!("HTTP {}", status.as_u16()),
    ))
}

async fn send_custom_webhook(
    http: &reqwest::Client,
    cfg: &Value,
    event: &NormalizedEvent,
) -> anyhow::Result<(String, String)> {
    let url = str_field(cfg, "url");
    let auth_token = str_field(cfg, "authToken");
    let sign_secret = str_field(cfg, "signSecret");

    let payload = json!({
        "title": event.title,
        "body": event.body,
        "source": event.source_label,
        "level": event.level.as_str(),
        "url": event.url,
        "eventType": event.event_type,
        "timestamp": now_ms(),
    });
    let body_bytes = serde_json::to_vec(&payload)?;

    let mut req = http
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .timeout(Duration::from_secs(15));
    if !auth_token.is_empty() {
        req = req.bearer_auth(auth_token);
    }
    if !sign_secret.is_empty() {
        let sig = hmac_sha256_hex(sign_secret, &body_bytes);
        req = req.header("X-Palveni-Signature", format!("sha256={sig}"));
    }

    let resp = req.body(body_bytes).send().await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!(
            "Webhook HTTP {}: {}",
            status.as_u16(),
            clip_utf8_bytes(&text, 200)
        );
    }
    Ok((
        format!("POST {url}"),
        format!("HTTP {} {}", status.as_u16(), clip_utf8_bytes(&text, 160)),
    ))
}

fn redact_jotby_url(post_url: &str) -> String {
    if let Some((prefix, rest)) = post_url.split_once("/p/")
        && rest.len() > 10
    {
        return format!("{prefix}/p/…{}", &rest[rest.len() - 8..]);
    }
    post_url.to_string()
}

#[cfg(test)]
mod tests {
    use super::resolve_serverchan_endpoint;

    #[test]
    fn serverchan_turbo_vs_v3_routing() {
        assert_eq!(
            resolve_serverchan_endpoint("SCT123456abcdef", ""),
            "https://sctapi.ftqq.com/SCT123456abcdef.send"
        );
        assert_eq!(
            resolve_serverchan_endpoint("sctp8421t99abcdef", ""),
            "https://8421.push.ft07.com/send/sctp8421t99abcdef.send"
        );
        assert_eq!(
            resolve_serverchan_endpoint("SCT999", "http://127.0.0.1:9000/sc/"),
            "http://127.0.0.1:9000/sc/SCT999.send"
        );
    }
}
