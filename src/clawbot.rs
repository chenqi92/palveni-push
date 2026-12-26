use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64_STD;
use qrcode::QrCode;
use qrcode::render::svg;
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::db::{ClawbotUserRecord, Database, now_ms};

pub const DEFAULT_ILINK_BASE: &str = "https://ilinkai.weixin.qq.com";
const PATH_PREFIX: &str = "/ilink/bot";
const CHANNEL_VERSION: &str = "1.0.2";
pub const CONTEXT_TOKEN_TTL_MS: i64 = 24 * 3600 * 1000;

fn random_uin_header() -> String {
    let rng = SystemRandom::new();
    let mut b = [0u8; 4];
    let _ = rng.fill(&mut b);
    let n = u32::from_le_bytes(b).max(1);
    B64_STD.encode(n.to_string().as_bytes())
}

fn random_19_digit_msg_id() -> String {
    let rng = SystemRandom::new();
    let mut b = [0u8; 19];
    let _ = rng.fill(&mut b);
    let mut s = String::with_capacity(19);
    s.push((b'1' + (b[0] % 9)) as char);
    for &x in &b[1..] {
        s.push((b'0' + (x % 10)) as char);
    }
    s
}

fn random_hex8() -> String {
    let rng = SystemRandom::new();
    let mut b = [0u8; 8];
    let _ = rng.fill(&mut b);
    hex::encode(b)
}

/// Renders an inline SVG QR code from any URL or QR payload string (zero external CDN).
pub fn render_qr_svg(content: &str) -> anyhow::Result<String> {
    let code = QrCode::new(content.as_bytes())
        .map_err(|e| anyhow::anyhow!("failed to encode QR code: {e}"))?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(220, 220)
        .dark_color(svg::Color("#111318"))
        .light_color(svg::Color("#ffffff"))
        .quiet_zone(true)
        .build())
}

fn ilink_headers(bot_token: Option<&str>) -> reqwest::header::HeaderMap {
    let mut h = reqwest::header::HeaderMap::new();
    h.insert(
        reqwest::header::CONTENT_TYPE,
        "application/json".parse().unwrap(),
    );
    h.insert("AuthorizationType", "ilink_bot_token".parse().unwrap());
    if let Ok(uin) = random_uin_header().parse() {
        h.insert("X-WECHAT-UIN", uin);
    }
    h.insert(
        reqwest::header::USER_AGENT,
        "palveni-push-clawbot/0.1".parse().unwrap(),
    );
    if let Some(tok) = bot_token
        && let Ok(val) = format!("Bearer {tok}").parse()
    {
        h.insert(reqwest::header::AUTHORIZATION, val);
    }
    h
}

#[derive(Debug, Deserialize)]
struct QrcodeApiResp {
    qrcode: String,
    qrcode_img_content: String,
}

#[derive(Debug, Deserialize)]
struct QrcodeStatusApiResp {
    status: Option<String>,
    bot_token: Option<String>,
    baseurl: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GetUpdatesMsg {
    from_user_id: Option<String>,
    to_user_id: Option<String>,
    context_token: Option<String>,
    message_type: Option<i64>,
    nickname: Option<String>,
    user_nickname: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GetUpdatesResp {
    ret: Option<i64>,
    errmsg: Option<String>,
    msgs: Option<Vec<GetUpdatesMsg>>,
    get_updates_buf: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClawbotLoginView {
    pub status: String,
    pub qr_svg: Option<String>,
    pub qr_content: Option<String>,
    pub expires_at: Option<i64>,
    pub last_inbound_at: Option<i64>,
    pub last_polled_at: Option<i64>,
    pub error: Option<String>,
    pub users: Vec<ClawbotUserSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClawbotUserSummary {
    pub user_id: String,
    pub nickname: Option<String>,
    pub last_inbound_at: i64,
    pub token_active: bool,
    pub expires_in_secs: i64,
}

pub struct IlinkSendResponse {
    pub http_status: u16,
    pub ret: Option<i64>,
    pub errmsg: Option<String>,
    pub msg_id: Option<String>,
    pub raw_text: String,
}

pub async fn send_ilink_text(
    http: &reqwest::Client,
    base_url: &str,
    bot_token: &str,
    to_user_id: &str,
    from_user_id: Option<&str>,
    context_token: &str,
    text: &str,
) -> anyhow::Result<IlinkSendResponse> {
    let base = base_url.trim_end_matches('/');
    let typing_url = format!("{base}{PATH_PREFIX}/sendtyping");
    let mut typing_payload = serde_json::Map::new();
    if let Some(from) = from_user_id {
        typing_payload.insert("from_user_id".to_string(), Value::String(from.to_string()));
    }
    typing_payload.insert(
        "to_user_id".to_string(),
        Value::String(to_user_id.to_string()),
    );
    typing_payload.insert(
        "context_token".to_string(),
        Value::String(context_token.to_string()),
    );
    let _ = http
        .post(&typing_url)
        .headers(ilink_headers(Some(bot_token)))
        .timeout(Duration::from_secs(4))
        .json(&typing_payload)
        .send()
        .await;

    let send_url = format!("{base}{PATH_PREFIX}/sendmessage");
    let t_ms = now_ms();
    let msg_digits = random_19_digit_msg_id();
    let client_id = format!("palveni_{}_{}", random_hex8(), t_ms);
    let placeholder = "__PALVENI_MSG_ID__";

    let mut msg_obj = serde_json::Map::new();
    msg_obj.insert(
        "message_id".to_string(),
        Value::String(placeholder.to_string()),
    );
    msg_obj.insert("client_id".to_string(), Value::String(client_id));
    if let Some(from) = from_user_id {
        msg_obj.insert("from_user_id".to_string(), Value::String(from.to_string()));
    }
    msg_obj.insert(
        "to_user_id".to_string(),
        Value::String(to_user_id.to_string()),
    );
    msg_obj.insert("session_id".to_string(), Value::String(String::new()));
    msg_obj.insert("group_id".to_string(), Value::String(String::new()));
    msg_obj.insert("message_type".to_string(), json!(2));
    msg_obj.insert("message_state".to_string(), json!(2));
    msg_obj.insert("create_time_ms".to_string(), json!(t_ms));
    msg_obj.insert("update_time_ms".to_string(), json!(t_ms));
    msg_obj.insert(
        "context_token".to_string(),
        Value::String(context_token.to_string()),
    );
    msg_obj.insert(
        "item_list".to_string(),
        json!([{
            "type": 1,
            "create_time_ms": t_ms,
            "update_time_ms": t_ms,
            "is_completed": true,
            "button_item_list": [],
            "text_item": { "text": text }
        }]),
    );

    let serialized = serde_json::to_string(&json!({ "msg": msg_obj }))?;
    // Tencent iLink protocol expects an unquoted 19-digit integer literal for message_id.
    let body_json = serialized.replace(
        &format!("\"message_id\":\"{placeholder}\""),
        &format!("\"message_id\":{msg_digits}"),
    );

    let resp = http
        .post(&send_url)
        .headers(ilink_headers(Some(bot_token)))
        .timeout(Duration::from_secs(15))
        .body(body_json)
        .send()
        .await?;
    let http_status = resp.status().as_u16();
    let raw_text = resp.text().await.unwrap_or_default();
    let parsed: Option<Value> = serde_json::from_str(&raw_text).ok();
    let ret = parsed
        .as_ref()
        .and_then(|v| v.get("ret"))
        .and_then(Value::as_i64);
    let errmsg = parsed
        .as_ref()
        .and_then(|v| v.get("errmsg"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let msg_id = parsed
        .as_ref()
        .and_then(|v| v.get("msg_id"))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });

    Ok(IlinkSendResponse {
        http_status,
        ret,
        errmsg,
        msg_id,
        raw_text,
    })
}

#[derive(Clone)]
pub struct ClawbotManager {
    db: Database,
    http: reqwest::Client,
    workers: Arc<Mutex<HashMap<String, CancellationToken>>>,
}

impl ClawbotManager {
    pub fn new(db: Database, http: reqwest::Client) -> Self {
        Self {
            db,
            http,
            workers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn channel_base_url(&self, channel_id: &str) -> String {
        if let Ok(Some(ch)) = self.db.get_channel(channel_id, false)
            && let Some(custom) = ch.config.get("baseUrl").and_then(Value::as_str)
            && !custom.trim().is_empty()
        {
            return custom.trim().trim_end_matches('/').to_string();
        }
        if let Ok(Some(sess)) = self.db.get_clawbot_session(channel_id)
            && !sess.base_url.trim().is_empty()
        {
            return sess.base_url.trim().trim_end_matches('/').to_string();
        }
        DEFAULT_ILINK_BASE.to_string()
    }

    pub fn restore_connected_sessions(&self) {
        let Ok(channels) = self.db.list_channels(false) else {
            return;
        };
        for ch in channels {
            if ch.kind == "clawbot"
                && ch.enabled
                && let Ok(Some(sess)) = self.db.get_clawbot_session(&ch.id)
                && sess.status == "connected"
                && sess.bot_token.is_some()
            {
                self.start_polling(&ch.id);
            }
        }
    }

    pub fn stop_all(&self) {
        let mut map = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        for (_, token) in map.drain() {
            token.cancel();
        }
    }

    pub fn stop_polling(&self, channel_id: &str) {
        let mut map = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(token) = map.remove(channel_id) {
            token.cancel();
        }
    }

    pub async fn start_qr_login(&self, channel_id: &str) -> anyhow::Result<ClawbotLoginView> {
        let ch = self
            .db
            .get_channel(channel_id, false)?
            .ok_or_else(|| anyhow::anyhow!("channel not found"))?;
        if ch.kind != "clawbot" {
            anyhow::bail!("channel is not a WeChat ClawBot channel");
        }
        self.stop_polling(channel_id);
        let base = self.channel_base_url(channel_id);
        let url = format!("{base}{PATH_PREFIX}/get_bot_qrcode?bot_type=3");
        let resp = self
            .http
            .get(&url)
            .headers(ilink_headers(None))
            .timeout(Duration::from_secs(12))
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            anyhow::bail!("get_bot_qrcode HTTP {status}: {text}");
        }
        let qr: QrcodeApiResp = resp.json().await?;
        if qr.qrcode.trim().is_empty() || qr.qrcode_img_content.trim().is_empty() {
            anyhow::bail!("iLink returned empty QR payload");
        }
        let expires_at = now_ms() + 5 * 60_000;
        self.db.upsert_clawbot_qr(
            channel_id,
            &base,
            &qr.qrcode,
            &qr.qrcode_img_content,
            expires_at,
        )?;
        self.session_view(channel_id)
    }

    pub async fn poll_qr_status(&self, channel_id: &str) -> anyhow::Result<ClawbotLoginView> {
        let Some(sess) = self.db.get_clawbot_session(channel_id)? else {
            return Ok(self.empty_view());
        };
        if sess.status == "connected" {
            self.start_polling(channel_id);
            return self.session_view(channel_id);
        }
        let Some(qr_id) = sess.qrcode_id.as_deref() else {
            return self.session_view(channel_id);
        };
        if let Some(exp) = sess.qrcode_expires_at
            && exp < now_ms()
        {
            let mut view = self.session_view(channel_id)?;
            view.status = "expired_qr".to_string();
            return Ok(view);
        }

        let base = self.channel_base_url(channel_id);
        let url = format!("{base}{PATH_PREFIX}/get_qrcode_status");
        let resp = self
            .http
            .get(&url)
            .query(&[("qrcode", qr_id)])
            .headers(ilink_headers(None))
            .timeout(Duration::from_secs(10))
            .send()
            .await;

        if let Ok(r) = resp
            && r.status().is_success()
            && let Ok(st) = r.json::<QrcodeStatusApiResp>().await
            && st.status.as_deref() == Some("confirmed")
            && let Some(bot_token) = st.bot_token.as_deref()
        {
            let next_base = st
                .baseurl
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            self.db
                .mark_clawbot_connected(channel_id, bot_token, next_base)?;
            self.start_polling(channel_id);
            info!(channel_id, "WeChat ClawBot session connected");
        }
        self.session_view(channel_id)
    }

    pub fn logout(&self, channel_id: &str) -> anyhow::Result<ClawbotLoginView> {
        self.stop_polling(channel_id);
        self.db.disconnect_clawbot(channel_id)?;
        self.session_view(channel_id)
    }

    pub fn session_view(&self, channel_id: &str) -> anyhow::Result<ClawbotLoginView> {
        let Some(sess) = self.db.get_clawbot_session(channel_id)? else {
            return Ok(self.empty_view());
        };
        let now = now_ms();
        let users = self
            .db
            .list_clawbot_users(channel_id)?
            .into_iter()
            .map(|u| summarize_user(u, now))
            .collect();

        let qr_svg = sess.qrcode_content.as_deref().and_then(|c| {
            if c.starts_with("<svg") {
                Some(c.to_string())
            } else {
                render_qr_svg(c).ok()
            }
        });

        Ok(ClawbotLoginView {
            status: sess.status,
            qr_svg,
            qr_content: sess.qrcode_content,
            expires_at: sess.qrcode_expires_at,
            last_inbound_at: sess.last_inbound_at,
            last_polled_at: sess.last_polled_at,
            error: sess.last_error,
            users,
        })
    }

    fn empty_view(&self) -> ClawbotLoginView {
        ClawbotLoginView {
            status: "idle".to_string(),
            qr_svg: None,
            qr_content: None,
            expires_at: None,
            last_inbound_at: None,
            last_polled_at: None,
            error: None,
            users: Vec::new(),
        }
    }

    pub fn start_polling(&self, channel_id: &str) {
        let mut map = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        if map.contains_key(channel_id) {
            return;
        }
        let token = CancellationToken::new();
        map.insert(channel_id.to_string(), token.clone());
        drop(map);

        let db = self.db.clone();
        let http = self.http.clone();
        let workers = self.workers.clone();
        let cid = channel_id.to_string();

        tokio::spawn(async move {
            poll_loop(&db, &http, &cid, token).await;
            let mut map = workers.lock().unwrap_or_else(|e| e.into_inner());
            map.remove(&cid);
        });
    }
}

fn summarize_user(u: ClawbotUserRecord, now: i64) -> ClawbotUserSummary {
    let rem_ms = u.last_inbound_at + CONTEXT_TOKEN_TTL_MS - now;
    ClawbotUserSummary {
        user_id: u.user_id,
        nickname: u.nickname,
        last_inbound_at: u.last_inbound_at,
        token_active: rem_ms > 0,
        expires_in_secs: (rem_ms.max(0)) / 1000,
    }
}

async fn poll_loop(
    db: &Database,
    http: &reqwest::Client,
    channel_id: &str,
    cancel: CancellationToken,
) {
    debug!(channel_id, "ClawBot long-polling loop started");
    while !cancel.is_cancelled() {
        let Ok(Some(sess)) = db.get_clawbot_session(channel_id) else {
            break;
        };
        let Some(bot_token) = sess.bot_token.as_deref() else {
            break;
        };
        if sess.status != "connected" {
            break;
        }
        let base = if let Ok(Some(ch)) = db.get_channel(channel_id, false)
            && let Some(custom) = ch.config.get("baseUrl").and_then(Value::as_str)
            && !custom.trim().is_empty()
        {
            custom.trim().trim_end_matches('/').to_string()
        } else {
            sess.base_url.trim_end_matches('/').to_string()
        };

        let url = format!("{base}{PATH_PREFIX}/getupdates");
        let req_fut = http
            .post(&url)
            .headers(ilink_headers(Some(bot_token)))
            .timeout(Duration::from_secs(40))
            .json(&json!({
                "get_updates_buf": sess.updates_buf,
                "base_info": { "channel_version": CHANNEL_VERSION }
            }))
            .send();

        let result = tokio::select! {
            _ = cancel.cancelled() => break,
            r = req_fut => r,
        };

        match result {
            Ok(resp) if resp.status().is_success() => match resp.json::<GetUpdatesResp>().await {
                Ok(body) => {
                    if body.ret == Some(-14) {
                        warn!(channel_id, "ClawBot session expired (ret=-14)");
                        let _ = db.update_clawbot_poll(
                            channel_id,
                            None,
                            None,
                            None,
                            Some("会话已过期 (-14)，请重新扫码绑定"),
                            true,
                        );
                        break;
                    }
                    let now = now_ms();
                    let mut latest_bot_id: Option<String> = None;
                    let mut saw_inbound = false;
                    if let Some(msgs) = body.msgs {
                        for m in msgs {
                            if m.message_type == Some(1)
                                && let (Some(from_id), Some(ctx_tok)) =
                                    (m.from_user_id.as_deref(), m.context_token.as_deref())
                            {
                                let nick = m.user_nickname.as_deref().or(m.nickname.as_deref());
                                let _ =
                                    db.upsert_clawbot_user(channel_id, from_id, nick, ctx_tok, now);
                                if let Some(to_id) = m.to_user_id {
                                    latest_bot_id = Some(to_id);
                                }
                                saw_inbound = true;
                            }
                        }
                    }
                    let _ = db.update_clawbot_poll(
                        channel_id,
                        body.get_updates_buf.as_deref(),
                        latest_bot_id.as_deref(),
                        saw_inbound.then_some(now),
                        body.errmsg.as_deref(),
                        false,
                    );
                }
                Err(e) => {
                    let _ = db.update_clawbot_poll(
                        channel_id,
                        None,
                        None,
                        None,
                        Some(&format!("invalid getupdates JSON: {e}")),
                        false,
                    );
                    tokio::select! {
                        _ = cancel.cancelled() => break,
                        _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                    }
                }
            },
            Ok(resp) => {
                let code = resp.status();
                let _ = db.update_clawbot_poll(
                    channel_id,
                    None,
                    None,
                    None,
                    Some(&format!("getupdates HTTP {code}")),
                    false,
                );
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
            Err(e) => {
                let _ = db.update_clawbot_poll(
                    channel_id,
                    None,
                    None,
                    None,
                    Some(&format!("poll network error: {e}")),
                    false,
                );
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                }
            }
        }
    }
}
