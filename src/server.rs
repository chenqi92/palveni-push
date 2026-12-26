use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest as _, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::WebAuth;
use crate::channels::validate_channel_config;
use crate::config::PushConfig;
use crate::crypto::verify_hmac_sha256;
use crate::db::mask_channel_config;
use crate::engine::PushEngine;
use crate::netinfo::is_local_network;
use crate::normalize::{EventLevel, NormalizedEvent, normalize_inbound};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_CSS: &str = include_str!("../web/app.css");
const APP_JS: &str = include_str!("../web/app.js");
const ICON_SVG: &str = include_str!("../web/icon.svg");

pub const CSRF_HEADER: &str = "x-palveni-request";
const CSP_VALUE: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<PushConfig>,
    pub engine: PushEngine,
    pub auth: WebAuth,
    /// When serving over a trusted NAS Unix gateway socket (fnOS), NAS admin headers authenticate.
    pub trusted_gateway: bool,
}

pub fn build_router(state: AppState) -> Router {
    let public_hooks = Router::new()
        .route("/healthz", get(healthz))
        .route(
            "/hook/{token}",
            post(handle_webhook_post).get(handle_webhook_get_query),
        )
        .route("/hook/{token}/{body}", get(handle_webhook_get_one))
        .route("/hook/{token}/{title}/{body}", get(handle_webhook_get_two))
        .layer(DefaultBodyLimit::max(1024 * 1024));

    let protected_api = Router::new()
        .route("/api/overview", get(api_overview))
        .route(
            "/api/channels",
            get(api_list_channels).post(api_create_channel),
        )
        .route(
            "/api/channels/{id}",
            put(api_update_channel).delete(api_delete_channel),
        )
        .route("/api/channels/{id}/test", post(api_test_channel))
        .route("/api/clawbot/{id}/login/start", post(api_clawbot_start))
        .route("/api/clawbot/{id}/login/status", get(api_clawbot_status))
        .route("/api/clawbot/{id}/logout", post(api_clawbot_logout))
        .route(
            "/api/sources",
            get(api_list_sources).post(api_create_source),
        )
        .route(
            "/api/sources/{id}",
            put(api_update_source).delete(api_delete_source),
        )
        .route("/api/sources/{id}/rotate", post(api_rotate_source))
        .route("/api/sources/{id}/test", post(api_test_source))
        .route("/api/send", post(api_quick_send))
        .route("/api/deliveries", get(api_list_deliveries))
        .route("/api/deliveries/{id}/retry", post(api_retry_delivery))
        .route("/api/auth/password", post(api_change_password))
        .route("/api/auth/logout", post(api_logout))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            require_admin_session,
        ));

    let auth_api = Router::new()
        .route("/api/auth/state", get(api_auth_state))
        .route("/api/auth/setup", post(api_auth_setup))
        .route("/api/auth/login", post(api_auth_login));

    let web_assets = Router::new()
        .route("/", get(serve_index))
        .route("/index.html", get(serve_index))
        .route("/app.css", get(serve_css))
        .route("/app.js", get(serve_js))
        .route("/icon.svg", get(serve_icon));

    let admin_surface = Router::new()
        .merge(web_assets)
        .merge(auth_api)
        .merge(protected_api)
        .layer(DefaultBodyLimit::max(512 * 1024))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            enforce_lan_and_security_headers,
        ));

    Router::new()
        .merge(public_hooks)
        .merge(admin_surface)
        .with_state(state)
}

fn peer_ip_from_req(req: &Request) -> IpAddr {
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn is_gateway_admin(state: &AppState, headers: &HeaderMap) -> bool {
    if !state.trusted_gateway {
        return false;
    }
    headers
        .get("x-trim-isadmin")
        .or_else(|| headers.get("x-trim-admin"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s == "1" || s.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

async fn enforce_lan_and_security_headers(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if !state.trusted_gateway && !state.config.allow_wan_admin {
        let ip = peer_ip_from_req(&req);
        if !is_local_network(ip, state.config.allow_cgnat) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "Admin console is restricted to local network addresses."
                })),
            )
                .into_response();
        }
    }

    // Mutating admin API calls require X-Palveni-Request header to block cross-origin form POSTs.
    if req.uri().path().starts_with("/api/")
        && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        && !req.headers().contains_key(CSRF_HEADER)
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "Missing X-Palveni-Request header" })),
        )
            .into_response();
    }

    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP_VALUE),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

async fn require_admin_session(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    if is_gateway_admin(&state, req.headers()) {
        return next.run(req).await;
    }
    if let Some(tok) = extract_bearer(req.headers())
        && state.auth.verify_session(tok)
    {
        return next.run(req).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "Unauthorized" })),
    )
        .into_response()
}

// ---- Static assets ----

async fn serve_index() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        INDEX_HTML,
    )
}

async fn serve_css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], APP_CSS)
}

async fn serve_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        APP_JS,
    )
}

async fn serve_icon() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")],
        ICON_SVG,
    )
}

async fn healthz() -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

// ---- Auth endpoints ----

async fn api_auth_state(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let authed = is_gateway_admin(&state, &headers)
        || extract_bearer(&headers)
            .map(|t| state.auth.verify_session(t))
            .unwrap_or(false);
    Json(json!({
        "initialized": state.auth.is_initialized() || state.trusted_gateway,
        "authenticated": authed,
        "viaGateway": is_gateway_admin(&state, &headers),
        "allowWanAdmin": state.config.allow_wan_admin,
        "publicUrl": state.config.public_url,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetupBody {
    setup_code: String,
    password: String,
    #[serde(default)]
    remember: bool,
}

async fn api_auth_setup(State(state): State<AppState>, req: Request) -> Response {
    let ip = peer_ip_from_req(&req);
    let Ok(Json(body)) = axum::extract::Json::<SetupBody>::from_request(req, &state).await else {
        return api_err(StatusCode::BAD_REQUEST, "无效的请求体");
    };
    match state
        .auth
        .setup(ip, &body.setup_code, &body.password, body.remember)
    {
        Ok(token) => Json(json!({ "ok": true, "token": token })).into_response(),
        Err(f) => {
            let code = match f {
                crate::auth::AuthFailure::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
                crate::auth::AuthFailure::AlreadyInitialized => StatusCode::CONFLICT,
                crate::auth::AuthFailure::PasswordTooShort => StatusCode::BAD_REQUEST,
                _ => StatusCode::UNAUTHORIZED,
            };
            api_err(code, f.message())
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginBody {
    password: String,
    #[serde(default)]
    remember: bool,
}

async fn api_auth_login(State(state): State<AppState>, req: Request) -> Response {
    let ip = peer_ip_from_req(&req);
    let Ok(Json(body)) = axum::extract::Json::<LoginBody>::from_request(req, &state).await else {
        return api_err(StatusCode::BAD_REQUEST, "无效的请求体");
    };
    match state.auth.login(ip, &body.password, body.remember) {
        Ok(token) => Json(json!({ "ok": true, "token": token })).into_response(),
        Err(f) => {
            let code = match f {
                crate::auth::AuthFailure::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
                _ => StatusCode::UNAUTHORIZED,
            };
            api_err(code, f.message())
        }
    }
}

async fn api_logout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Some(tok) = extract_bearer(&headers) {
        state.auth.logout(tok);
    }
    Json(json!({ "ok": true }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordBody {
    current_password: String,
    new_password: String,
}

async fn api_change_password(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ChangePasswordBody>,
) -> Response {
    let keep = extract_bearer(&headers);
    match state
        .auth
        .change_password(&body.current_password, &body.new_password, keep)
    {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(f) => api_err(StatusCode::BAD_REQUEST, f.message()),
    }
}

// ---- Admin resource endpoints ----

async fn api_overview(State(state): State<AppState>) -> Response {
    let stats = match state.engine.db.overview_stats() {
        Ok(s) => s,
        Err(e) => return api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    let channels = state.engine.db.list_channels(true).unwrap_or_default();
    let sources = state.engine.db.list_sources(true).unwrap_or_default();
    let deliveries = state.engine.db.list_deliveries(20).unwrap_or_default();
    Json(json!({
        "stats": stats,
        "channels": channels,
        "sources": sources,
        "recentDeliveries": deliveries,
    }))
    .into_response()
}

async fn api_list_channels(State(state): State<AppState>) -> Response {
    match state.engine.db.list_channels(true) {
        Ok(mut list) => {
            let mut enriched = Vec::with_capacity(list.len());
            for ch in list.drain(..) {
                let clawbot = if ch.kind == "clawbot" {
                    state.engine.clawbot.session_view(&ch.id).ok()
                } else {
                    None
                };
                enriched.push(json!({
                    "channel": ch,
                    "clawbot": clawbot,
                }));
            }
            Json(json!({ "items": enriched })).into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpsertChannelBody {
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    config: Value,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_true() -> bool {
    true
}

async fn api_create_channel(
    State(state): State<AppState>,
    Json(body): Json<UpsertChannelBody>,
) -> Response {
    if body.name.trim().is_empty() || body.name.chars().count() > 64 {
        return api_err(StatusCode::BAD_REQUEST, "请输入 1 至 64 字符的渠道名称");
    }
    if let Err(e) = validate_channel_config(body.kind.trim(), &body.config) {
        return api_err(StatusCode::BAD_REQUEST, &e.to_string());
    }
    match state
        .engine
        .db
        .create_channel(&body.name, &body.kind, &body.config, body.enabled)
    {
        Ok(mut ch) => {
            ch.config = mask_channel_config(&ch.kind, &ch.config);
            Json(json!({ "channel": ch })).into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn api_update_channel(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpsertChannelBody>,
) -> Response {
    if body.name.trim().is_empty() || body.name.chars().count() > 64 {
        return api_err(StatusCode::BAD_REQUEST, "请输入 1 至 64 字符的渠道名称");
    }
    let Some(existing) = state.engine.db.get_channel(&id, false).ok().flatten() else {
        return api_err(StatusCode::NOT_FOUND, "渠道不存在");
    };
    let merged_cfg = crate::db::merge_masked_config(&existing.kind, &existing.config, &body.config);
    if let Err(e) = validate_channel_config(&existing.kind, &merged_cfg) {
        return api_err(StatusCode::BAD_REQUEST, &e.to_string());
    }
    match state
        .engine
        .db
        .update_channel(&id, &body.name, &body.config, body.enabled)
    {
        Ok(mut ch) => {
            if ch.kind == "clawbot" && !ch.enabled {
                state.engine.clawbot.stop_polling(&ch.id);
            }
            ch.config = mask_channel_config(&ch.kind, &ch.config);
            Json(json!({ "channel": ch })).into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn api_delete_channel(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    state.engine.clawbot.stop_polling(&id);
    match state.engine.db.delete_channel(&id) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => api_err(StatusCode::NOT_FOUND, "渠道不存在"),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct TestMessageBody {
    title: Option<String>,
    body: Option<String>,
    level: Option<String>,
    url: Option<String>,
}

async fn api_test_channel(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<TestMessageBody>>,
) -> Response {
    let Some(channel) = state.engine.db.get_channel(&id, false).ok().flatten() else {
        return api_err(StatusCode::NOT_FOUND, "渠道不存在");
    };
    let req = body.map(|b| b.0).unwrap_or_default();
    let ev = NormalizedEvent {
        title: req
            .title
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Palveni Push 渠道连通测试".to_string()),
        body: req
            .body
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                format!(
                    "渠道「{}」连接正常，可以开始接收 MoviePilot / NASTool 与系统通知。",
                    channel.name
                )
            }),
        source_label: "Palveni Push".to_string(),
        level: req
            .level
            .as_deref()
            .map(EventLevel::from_loose)
            .unwrap_or(EventLevel::Info),
        url: req.url.filter(|s| !s.trim().is_empty()),
        event_type: "test".to_string(),
    };
    match state
        .engine
        .dispatch_direct("渠道测试", &[channel], &ev)
        .await
    {
        Ok(report) => Json(json!({ "report": report })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

// ---- WeChat ClawBot QR endpoints ----

async fn api_clawbot_start(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.engine.clawbot.start_qr_login(&id).await {
        Ok(view) => Json(json!({ "ok": true, "session": view })).into_response(),
        Err(e) => api_err(StatusCode::BAD_GATEWAY, &e.to_string()),
    }
}

async fn api_clawbot_status(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.engine.clawbot.poll_qr_status(&id).await {
        Ok(view) => Json(json!({ "ok": true, "session": view })).into_response(),
        Err(e) => api_err(StatusCode::BAD_GATEWAY, &e.to_string()),
    }
}

async fn api_clawbot_logout(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.engine.clawbot.logout(&id) {
        Ok(view) => Json(json!({ "ok": true, "session": view })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

// ---- Sources endpoints ----

async fn api_list_sources(State(state): State<AppState>) -> Response {
    match state.engine.db.list_sources(true) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpsertSourceBody {
    name: String,
    #[serde(default = "default_preset")]
    preset: String,
    hmac_secret: Option<String>,
    #[serde(default)]
    channel_ids: Vec<String>,
    #[serde(default)]
    title_prefix: String,
    #[serde(default)]
    keyword_filter: String,
    #[serde(default = "default_rate")]
    rate_limit_per_min: u32,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_preset() -> String {
    "auto".to_string()
}

fn default_rate() -> u32 {
    60
}

async fn api_create_source(
    State(state): State<AppState>,
    Json(body): Json<UpsertSourceBody>,
) -> Response {
    if body.name.trim().is_empty() || body.name.chars().count() > 64 {
        return api_err(StatusCode::BAD_REQUEST, "请输入 1 至 64 字符的来源名称");
    }
    match state.engine.db.create_source(
        &body.name,
        &body.preset,
        body.hmac_secret.as_deref(),
        &body.channel_ids,
        &body.title_prefix,
        &body.keyword_filter,
        body.rate_limit_per_min,
        body.enabled,
    ) {
        Ok(source) => Json(json!({ "source": source })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn api_update_source(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<UpsertSourceBody>,
) -> Response {
    if body.name.trim().is_empty() || body.name.chars().count() > 64 {
        return api_err(StatusCode::BAD_REQUEST, "请输入 1 至 64 字符的来源名称");
    }
    match state.engine.db.update_source(
        &id,
        &body.name,
        &body.preset,
        body.hmac_secret.as_deref(),
        &body.channel_ids,
        &body.title_prefix,
        &body.keyword_filter,
        body.rate_limit_per_min,
        body.enabled,
    ) {
        Ok(source) => Json(json!({ "source": source })).into_response(),
        Err(e) => api_err(StatusCode::BAD_REQUEST, &e.to_string()),
    }
}

async fn api_rotate_source(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.engine.db.rotate_source_token(&id) {
        Ok(source) => Json(json!({ "source": source })).into_response(),
        Err(e) => api_err(StatusCode::NOT_FOUND, &e.to_string()),
    }
}

async fn api_delete_source(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.engine.db.delete_source(&id) {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => api_err(StatusCode::NOT_FOUND, "来源不存在"),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn api_test_source(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Some(source) = state.engine.db.get_source(&id, false).ok().flatten() else {
        return api_err(StatusCode::NOT_FOUND, "来源不存在");
    };
    let sample_payload = match source.preset.as_str() {
        "moviepilot" => json!({
            "title": "MoviePilot 每日刷流统计",
            "text": "今日总上传：284.6 GB\n今日总下载：19.4 GB\n活跃刷流种子：12 个（全部运行正常）",
            "type": "站点刷流"
        }),
        "nastool" => json!({
            "title": "NASTool 刷流汇总日报",
            "message": "过去 24 小时上传量：196.2 GB · 分享率稳步提升"
        }),
        "qinglong" => json!({
            "title": "青龙定时任务完成",
            "content": "每日签到与积分任务已全部执行成功（耗时 4.2s）"
        }),
        "qbittorrent" => json!({
            "name": "Ubuntu-26.04-Server-arm64.iso",
            "category": "Linux",
            "size": "2.8 GB",
            "save_path": "/downloads/iso"
        }),
        "uptime_kuma" => json!({
            "heartbeat": { "status": 1, "msg": "200 - OK (18ms)" },
            "monitor": { "name": "Home NAS", "url": "https://nas.local" }
        }),
        _ => json!({
            "title": format!("{} 模拟推送测试", source.name),
            "body": "入站 Webhook 解析与多渠道分发链路运行正常。"
        }),
    };
    let raw = serde_json::to_vec(&sample_payload).unwrap_or_default();
    let ev = match normalize_inbound(
        &source.preset,
        &source.name,
        &HeaderMap::new(),
        &HashMap::new(),
        &raw,
    ) {
        Ok(e) => e,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, &e.to_string()),
    };
    match state.engine.dispatch_from_source(&source, ev).await {
        Ok(report) => Json(json!({ "report": report })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

// ---- Quick Send & Deliveries ----

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuickSendBody {
    #[serde(default)]
    channel_ids: Vec<String>,
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    level: String,
    url: Option<String>,
}

async fn api_quick_send(State(state): State<AppState>, Json(req): Json<QuickSendBody>) -> Response {
    if req.title.trim().is_empty() && req.body.trim().is_empty() {
        return api_err(StatusCode::BAD_REQUEST, "标题或正文不能为空");
    }
    let all = state.engine.db.list_channels(false).unwrap_or_default();
    let targets: Vec<_> = all
        .into_iter()
        .filter(|c| {
            if req.channel_ids.is_empty() {
                c.enabled
            } else {
                req.channel_ids.iter().any(|id| id == &c.id)
            }
        })
        .collect();
    if targets.is_empty() {
        return api_err(StatusCode::BAD_REQUEST, "未找到可用的目标渠道");
    }
    let source_label = if req.source.trim().is_empty() {
        "控制台直发"
    } else {
        req.source.trim()
    };
    let ev = NormalizedEvent {
        title: req.title.trim().to_string(),
        body: req.body.trim().to_string(),
        source_label: source_label.to_string(),
        level: EventLevel::from_loose(&req.level),
        url: req.url.filter(|s| !s.trim().is_empty()),
        event_type: "manual".to_string(),
    };
    match state
        .engine
        .dispatch_direct(source_label, &targets, &ev)
        .await
    {
        Ok(report) => Json(json!({ "report": report })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

#[derive(Deserialize, Default)]
struct DeliveryQuery {
    limit: Option<usize>,
}

async fn api_list_deliveries(
    State(state): State<AppState>,
    Query(q): Query<DeliveryQuery>,
) -> Response {
    match state.engine.db.list_deliveries(q.limit.unwrap_or(100)) {
        Ok(items) => Json(json!({ "items": items })).into_response(),
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn api_retry_delivery(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match state.engine.retry_delivery(&id).await {
        Ok(summary) => Json(json!({ "delivery": summary })).into_response(),
        Err(e) => api_err(StatusCode::BAD_REQUEST, &e.to_string()),
    }
}

// ---- Public Webhook Ingestion (`/hook/{token}`) ----

async fn handle_webhook_post(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> Response {
    ingest_webhook(&state, &token, &headers, &query, &raw_body, false).await
}

async fn handle_webhook_get_query(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    ingest_webhook(&state, &token, &headers, &query, &[], true).await
}

async fn handle_webhook_get_one(
    State(state): State<AppState>,
    Path((token, body)): Path<(String, String)>,
    Query(mut query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    query.entry("body".to_string()).or_insert(body);
    ingest_webhook(&state, &token, &headers, &query, &[], true).await
}

async fn handle_webhook_get_two(
    State(state): State<AppState>,
    Path((token, title, body)): Path<(String, String, String)>,
    Query(mut query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    query.entry("title".to_string()).or_insert(title);
    query.entry("body".to_string()).or_insert(body);
    ingest_webhook(&state, &token, &headers, &query, &[], true).await
}

async fn ingest_webhook(
    state: &AppState,
    token: &str,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    raw_body: &[u8],
    is_get: bool,
) -> Response {
    let Some(source) = state.engine.db.get_source_by_token(token).ok().flatten() else {
        return api_err(StatusCode::NOT_FOUND, "invalid webhook token");
    };
    if !source.enabled {
        return api_err(StatusCode::FORBIDDEN, "webhook source is paused");
    }
    if !state
        .engine
        .limiter
        .allow(&source.id, source.rate_limit_per_min)
    {
        return api_err(StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded");
    }

    if let Some(secret) = source.hmac_secret.as_deref()
        && !secret.is_empty()
    {
        if is_get {
            return api_err(
                StatusCode::METHOD_NOT_ALLOWED,
                "HMAC-protected webhook requires POST",
            );
        }
        let sig = headers
            .get("x-palveni-signature")
            .or_else(|| headers.get("x-hub-signature-256"))
            .or_else(|| headers.get("x-signature-256"))
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if sig.is_empty() || !verify_hmac_sha256(secret, raw_body, sig) {
            return api_err(StatusCode::UNAUTHORIZED, "invalid webhook HMAC signature");
        }
    }

    let event = match normalize_inbound(&source.preset, &source.name, headers, query, raw_body) {
        Ok(ev) => ev,
        Err(e) => return api_err(StatusCode::BAD_REQUEST, &e.to_string()),
    };

    match state.engine.dispatch_from_source(&source, event).await {
        Ok(report) => {
            let ok = report.failed == 0 || report.succeeded > 0;
            Json(json!({
                "ok": ok,
                "success": ok,
                "errcode": if ok { 0 } else { 500 },
                "errmsg": if ok { "ok" } else { "all target channels failed" },
                "code": if ok { 0 } else { 500 },
                "matched": report.matched_channels,
                "succeeded": report.succeeded,
                "failed": report.failed,
                "filtered": report.filtered,
            }))
            .into_response()
        }
        Err(e) => api_err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn api_err(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}
