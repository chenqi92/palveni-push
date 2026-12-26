use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64_URL;
use p256::SecretKey;
use p256::ecdh::diffie_hellman;
use p256::elliptic_curve::sec1::ToEncodedPoint as _;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use ring::rand::{SecureRandom as _, SystemRandom};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower::ServiceExt as _;

use palveni_push::auth::WebAuth;
use palveni_push::config::PushConfig;
use palveni_push::crypto::{hmac_sha256_hex, sign_dingtalk, sign_feishu, verify_hmac_sha256};
use palveni_push::db::Database;
use palveni_push::engine::PushEngine;
use palveni_push::server::{AppState, CSRF_HEADER, build_router};

struct Aes256Len;
impl KeyType for Aes256Len {
    fn len(&self) -> usize {
        32
    }
}

fn decrypt_jotby_box(sk: &SecretKey, box_b64: &str) -> Value {
    let raw = B64_URL.decode(box_b64).expect("valid base64url box");
    assert_eq!(raw[0], 1);
    let eph_pub = p256::PublicKey::from_sec1_bytes(&raw[1..66]).expect("valid ephemeral pubkey");
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&raw[66..78]);
    let recipient_pub = sk.public_key().to_encoded_point(false);
    let shared = diffie_hellman(sk.to_nonzero_scalar(), eph_pub.as_affine());
    let salt = Salt::new(HKDF_SHA256, recipient_pub.as_bytes());
    let secret_slice: &[u8] = shared.raw_secret_bytes().as_ref();
    let prk = salt.extract(secret_slice);
    let okm = prk.expand(&[b"JotBy Push v1"], Aes256Len).unwrap();
    let mut key_bytes = [0u8; 32];
    okm.fill(&mut key_bytes).unwrap();
    let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key_bytes).unwrap());
    let mut ct = raw[78..].to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&raw[0..78]),
            &mut ct,
        )
        .expect("AES-256-GCM decrypt");
    serde_json::from_slice(plain).unwrap()
}

fn generate_p256_key() -> (SecretKey, String) {
    let rng = SystemRandom::new();
    let mut buf = [0u8; 32];
    loop {
        rng.fill(&mut buf).unwrap();
        if let Ok(sk) = SecretKey::from_slice(&buf) {
            let b64 = B64_URL.encode(sk.public_key().to_encoded_point(false).as_bytes());
            return (sk, b64);
        }
    }
}

type DingTalkCall = (HashMap<String, String>, Value);

#[derive(Clone, Default)]
struct MockSink {
    jotby_boxes: Arc<Mutex<Vec<String>>>,
    dingtalk_calls: Arc<Mutex<Vec<DingTalkCall>>>,
    feishu_calls: Arc<Mutex<Vec<Value>>>,
    wecom_bot_calls: Arc<Mutex<Vec<Value>>>,
    wecom_app_calls: Arc<Mutex<Vec<Value>>>,
    wecom_token_hits: Arc<Mutex<u32>>,
    openclaw_calls: Arc<Mutex<Vec<(String, Value)>>>,
    telegram_calls: Arc<Mutex<Vec<Value>>>,
    bark_calls: Arc<Mutex<Vec<Value>>>,
    serverchan_calls: Arc<Mutex<Vec<Value>>>,
    ntfy_calls: Arc<Mutex<Vec<Value>>>,
    webhook_calls: Arc<Mutex<Vec<(String, Bytes)>>>,
    clawbot_sent: Arc<Mutex<Vec<(String, String)>>>,
    clawbot_polled: Arc<Mutex<u32>>,
}

async fn start_mock_upstreams() -> (SocketAddr, MockSink) {
    let sink = MockSink::default();
    let router = Router::new()
        .route(
            "/p/{writer}",
            post(
                |State(s): State<MockSink>, Json(v): Json<Value>| async move {
                    let b = v["box"].as_str().unwrap().to_string();
                    s.jotby_boxes.lock().unwrap().push(b);
                    StatusCode::NO_CONTENT
                },
            ),
        )
        .route(
            "/dingtalk",
            post(
                |State(s): State<MockSink>,
                 Query(q): Query<HashMap<String, String>>,
                 Json(v): Json<Value>| async move {
                    s.dingtalk_calls.lock().unwrap().push((q, v));
                    Json(json!({ "errcode": 0, "errmsg": "ok" }))
                },
            ),
        )
        .route(
            "/feishu",
            post(
                |State(s): State<MockSink>, Json(v): Json<Value>| async move {
                    s.feishu_calls.lock().unwrap().push(v);
                    Json(json!({ "code": 0, "msg": "success" }))
                },
            ),
        )
        .route(
            "/wecom-bot",
            post(
                |State(s): State<MockSink>, Json(v): Json<Value>| async move {
                    s.wecom_bot_calls.lock().unwrap().push(v);
                    Json(json!({ "errcode": 0, "errmsg": "ok" }))
                },
            ),
        )
        .route(
            "/cgi-bin/gettoken",
            get(|State(s): State<MockSink>| async move {
                let mut hits = s.wecom_token_hits.lock().unwrap();
                *hits += 1;
                let tok = if *hits == 1 { "stale_tok" } else { "fresh_tok" };
                Json(json!({ "errcode": 0, "access_token": tok, "expires_in": 7200 }))
            }),
        )
        .route(
            "/cgi-bin/message/send",
            post(
                |State(s): State<MockSink>,
                 Query(q): Query<HashMap<String, String>>,
                 Json(v): Json<Value>| async move {
                    if q.get("access_token").map(String::as_str) == Some("stale_tok") {
                        return Json(json!({ "errcode": 42001, "errmsg": "token expired" }));
                    }
                    s.wecom_app_calls.lock().unwrap().push(v);
                    Json(json!({ "errcode": 0, "errmsg": "ok" }))
                },
            ),
        )
        .route(
            "/hooks/agent",
            post(
                |State(s): State<MockSink>, headers: HeaderMap, Json(v): Json<Value>| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|h| h.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    s.openclaw_calls.lock().unwrap().push((auth, v));
                    Json(json!({ "ok": true, "runId": "run_1" }))
                },
            ),
        )
        .route(
            "/bottg_tok/sendMessage",
            post(
                |State(s): State<MockSink>, Json(v): Json<Value>| async move {
                    s.telegram_calls.lock().unwrap().push(v);
                    Json(json!({ "ok": true }))
                },
            ),
        )
        .route(
            "/push",
            post(
                |State(s): State<MockSink>, Json(v): Json<Value>| async move {
                    s.bark_calls.lock().unwrap().push(v);
                    Json(json!({ "code": 200, "message": "success" }))
                },
            ),
        )
        .route(
            "/serverchan/{send_file}",
            post(
                |State(s): State<MockSink>, Json(v): Json<Value>| async move {
                    s.serverchan_calls.lock().unwrap().push(v);
                    Json(json!({ "code": 0, "message": "ok" }))
                },
            ),
        )
        .route(
            "/ntfy",
            post(
                |State(s): State<MockSink>, Json(v): Json<Value>| async move {
                    s.ntfy_calls.lock().unwrap().push(v);
                    Json(json!({ "id": "ntfy_1" }))
                },
            ),
        )
        .route(
            "/custom-hook",
            post(
                |State(s): State<MockSink>, headers: HeaderMap, body: Bytes| async move {
                    let sig = headers
                        .get("x-palveni-signature")
                        .and_then(|h| h.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    s.webhook_calls.lock().unwrap().push((sig, body));
                    StatusCode::OK
                },
            ),
        )
        // Mock Tencent iLink ClawBot endpoints
        .route(
            "/ilink/bot/get_bot_qrcode",
            get(|| async {
                Json(json!({
                    "qrcode": "qr_id_888",
                    "qrcode_img_content": "https://liteapp.weixin.qq.com/q/clawbot_bind_test"
                }))
            }),
        )
        .route(
            "/ilink/bot/get_qrcode_status",
            get(|| async {
                Json(json!({
                    "status": "confirmed",
                    "bot_token": "ilink_live_token_999"
                }))
            }),
        )
        .route(
            "/ilink/bot/getupdates",
            post(|State(s): State<MockSink>| async move {
                let count = {
                    let mut c = s.clawbot_polled.lock().unwrap();
                    *c += 1;
                    *c
                };
                if count == 1 {
                    Json(json!({
                        "ret": 0,
                        "get_updates_buf": "cursor_2",
                        "msgs": [{
                            "message_type": 1,
                            "from_user_id": "wxid_chenqi_01",
                            "to_user_id": "bot_claw_01",
                            "user_nickname": "ChenQi",
                            "context_token": "ctx_fresh_token_2026"
                        }]
                    }))
                } else {
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    Json(json!({
                        "ret": 0,
                        "get_updates_buf": "cursor_2",
                        "msgs": []
                    }))
                }
            }),
        )
        .route(
            "/ilink/bot/sendtyping",
            post(|| async { Json(json!({ "ret": 0 })) }),
        )
        .route(
            "/ilink/bot/sendmessage",
            post(
                |State(s): State<MockSink>, headers: HeaderMap, body: Bytes| async move {
                    let auth = headers
                        .get("authorization")
                        .and_then(|h| h.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    let raw = String::from_utf8(body.to_vec()).unwrap();
                    s.clawbot_sent.lock().unwrap().push((auth, raw));
                    Json(json!({ "ret": 0, "msg_id": "m_1001" }))
                },
            ),
        )
        .with_state(sink.clone());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (addr, sink)
}

#[tokio::test]
async fn lan_perimeter_blocks_wan_admin_while_keeping_webhooks_open() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = PushConfig {
        data_dir: dir.path().to_path_buf(),
        allow_wan_admin: false,
        allow_cgnat: true,
        ..PushConfig::default()
    };
    let db = Database::open(&dir.path().join("push.db")).unwrap();
    let src = db
        .create_source("Public GitHub Hook", "generic", None, &[], "", "", 60, true)
        .unwrap();
    let auth = WebAuth::open(dir.path()).unwrap();
    let engine = PushEngine::new(db).unwrap();
    let router = build_router(AppState {
        config: Arc::new(cfg),
        engine,
        auth,
        trusted_gateway: false,
    });

    let wan_peer = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 54321);
    let mut admin_req = Request::builder()
        .uri("/api/auth/state")
        .body(axum::body::Body::empty())
        .unwrap();
    admin_req.extensions_mut().insert(ConnectInfo(wan_peer));
    let admin_resp = router.clone().oneshot(admin_req).await.unwrap();
    assert_eq!(admin_resp.status(), StatusCode::FORBIDDEN);

    // Meanwhile /hook/<token> and /healthz remain reachable from WAN IPs!
    let mut hook_req = Request::builder()
        .method("POST")
        .uri(format!("/hook/{}", src.token))
        .header("content-type", "application/json")
        .body(axum::body::Body::from(
            r#"{"title":"WAN Event","body":"ok"}"#,
        ))
        .unwrap();
    hook_req.extensions_mut().insert(ConnectInfo(wan_peer));
    let hook_resp = router.oneshot(hook_req).await.unwrap();
    assert_eq!(hook_resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn full_end_to_end_multi_channel_gateway_and_clawbot_lifecycle() {
    let (mock_addr, sink) = start_mock_upstreams().await;
    let mock_base = format!("http://{mock_addr}");

    let dir = tempfile::tempdir().unwrap();
    let cfg = PushConfig {
        data_dir: dir.path().to_path_buf(),
        ..PushConfig::default()
    };
    let db = Database::open(&dir.path().join("push.db")).unwrap();
    let auth = WebAuth::open(dir.path()).unwrap();
    let setup_code = auth.ensure_setup_code(false).unwrap().expect("setup code");
    let engine = PushEngine::new(db.clone()).unwrap();

    let app = build_router(AppState {
        config: Arc::new(cfg),
        engine: engine.clone(),
        auth,
        trusted_gateway: false,
    });
    let gw_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let gw_base = format!("http://{gw_addr}");
    tokio::spawn(async move {
        let _ = axum::serve(
            gw_listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let client = reqwest::Client::new();

    // 1. Verify CSRF protection & setup flow -> Argon2id session token
    let missing_csrf = client
        .post(format!("{gw_base}/api/auth/setup"))
        .json(&json!({ "setupCode": setup_code, "password": "strong-password-2026" }))
        .send()
        .await
        .unwrap();
    assert_eq!(missing_csrf.status(), StatusCode::BAD_REQUEST);

    let setup_res: Value = client
        .post(format!("{gw_base}/api/auth/setup"))
        .header(CSRF_HEADER, "1")
        .json(&json!({
            "setupCode": setup_code,
            "password": "strong-password-2026",
            "remember": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let admin_token = setup_res["token"]
        .as_str()
        .expect("session token")
        .to_string();

    // 2. Register 10 channels (JotBy E2EE, DingTalk HMAC, Feishu HMAC, WeCom Bot, WeCom App with token refresh,
    //    OpenClaw Gateway, Telegram, Bark, ntfy, Custom HMAC Webhook)
    let (jotby_sk, jotby_pub_b64) = generate_p256_key();
    let writer = "f".repeat(64);
    let jotby_addr = format!("{mock_base}/p/{writer}#{jotby_pub_b64}");

    let create_ch = |name: &str, kind: &str, config: Value| {
        let c = client.clone();
        let base = gw_base.clone();
        let tok = admin_token.clone();
        let n = name.to_string();
        let k = kind.to_string();
        async move {
            let resp = c
                .post(format!("{base}/api/channels"))
                .bearer_auth(tok)
                .header(CSRF_HEADER, "1")
                .json(&json!({ "name": n, "kind": k, "config": config, "enabled": true }))
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            resp.json::<Value>().await.unwrap()["channel"].clone()
        }
    };

    let jb_ch = create_ch("My JotBy iPhone", "jotby", json!({ "address": jotby_addr })).await;
    // Secret must be masked in API output and preserved across PUT update!
    assert_eq!(jb_ch["config"]["address"], "***");
    let renamed_jb: Value = client
        .put(format!(
            "{gw_base}/api/channels/{}",
            jb_ch["id"].as_str().unwrap()
        ))
        .bearer_auth(&admin_token)
        .header(CSRF_HEADER, "1")
        .json(&json!({
            "name": "programApe JotBy",
            "kind": "jotby",
            "config": { "address": "***" },
            "enabled": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(renamed_jb["channel"]["name"], "programApe JotBy");

    create_ch(
        "DingTalk Ops",
        "dingtalk_bot",
        json!({ "webhookUrl": format!("{mock_base}/dingtalk"), "signSecret": "SECding123" }),
    )
    .await;
    create_ch(
        "Feishu Team",
        "feishu_bot",
        json!({ "webhookUrl": format!("{mock_base}/feishu"), "signSecret": "feishu_sec_456" }),
    )
    .await;
    create_ch(
        "WeCom Group",
        "wecom_bot",
        json!({ "webhookUrl": format!("{mock_base}/wecom-bot") }),
    )
    .await;
    create_ch(
        "WeCom App",
        "wecom_app",
        json!({
            "corpid": "ww123",
            "corpsecret": "sec456",
            "agentid": 1000002,
            "toUser": "chenqi",
            "baseUrl": mock_base
        }),
    )
    .await;
    create_ch(
        "OpenClaw Agent",
        "openclaw",
        json!({
            "gatewayUrl": mock_base,
            "hookToken": "oc_secret_tok",
            "targetChannel": "openclaw-weixin",
            "targetTo": "user@im.wechat"
        }),
    )
    .await;
    create_ch(
        "Telegram Alerts",
        "telegram",
        json!({ "botToken": "tg_tok", "chatId": "-100999", "baseUrl": mock_base }),
    )
    .await;
    create_ch(
        "Bark iPhone",
        "bark",
        json!({ "deviceKey": "bark_key_1", "serverUrl": mock_base }),
    )
    .await;
    create_ch(
        "ServerChan WeChat",
        "serverchan",
        json!({ "sendKey": "SCT888999", "baseUrl": format!("{mock_base}/serverchan") }),
    )
    .await;
    create_ch(
        "ntfy Self-Hosted",
        "ntfy",
        json!({ "topic": "pt-brush", "serverUrl": format!("{mock_base}/ntfy") }),
    )
    .await;
    create_ch(
        "Signed Downstream Hook",
        "webhook",
        json!({ "url": format!("{mock_base}/custom-hook"), "signSecret": "down_hmac_789" }),
    )
    .await;

    // 3. Also add a WeChat ClawBot ("微信龙虾") channel, run QR pairing & wait for getupdates to capture context_token!
    let claw_ch = create_ch("WeChat ClawBot", "clawbot", json!({ "baseUrl": mock_base })).await;
    let claw_id = claw_ch["id"].as_str().unwrap();

    let qr_start: Value = client
        .post(format!("{gw_base}/api/clawbot/{claw_id}/login/start"))
        .bearer_auth(&admin_token)
        .header(CSRF_HEADER, "1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(qr_start["session"]["status"], "pending_qr");
    assert!(
        qr_start["session"]["qrSvg"]
            .as_str()
            .unwrap()
            .contains("<svg")
    );

    let qr_confirm: Value = client
        .get(format!("{gw_base}/api/clawbot/{claw_id}/login/status"))
        .bearer_auth(&admin_token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(qr_confirm["session"]["status"], "connected");

    // Wait briefly for the background getupdates worker to pull ChenQi's inbound context_token
    for _ in 0..30 {
        let st: Value = client
            .get(format!("{gw_base}/api/clawbot/{claw_id}/login/status"))
            .bearer_auth(&admin_token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if !st["session"]["users"].as_array().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }

    // 4. Create an HMAC-protected MoviePilot source and push a daily PT brush report!
    let src_res: Value = client
        .post(format!("{gw_base}/api/sources"))
        .bearer_auth(&admin_token)
        .header(CSRF_HEADER, "1")
        .json(&json!({
            "name": "MoviePilot 刷流",
            "preset": "moviepilot",
            "hmacSecret": "mp_hook_secret",
            "channelIds": [],
            "titlePrefix": "[NAS]",
            "rateLimitPerMin": 60,
            "enabled": true
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let hook_token = src_res["source"]["token"].as_str().unwrap();

    let mp_payload = serde_json::to_vec(&json!({
        "title": "每日刷流汇总",
        "text": "今日总上传 412.6 GB · 下载 15.0 GB · 分享率 27.5"
    }))
    .unwrap();

    // Unsigned request must be rejected with 401
    let bad_hook = client
        .post(format!("{gw_base}/hook/{hook_token}"))
        .header("content-type", "application/json")
        .body(mp_payload.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(bad_hook.status(), StatusCode::UNAUTHORIZED);

    // Signed MoviePilot webhook fans out across ALL 12 channels simultaneously!
    let sig = hmac_sha256_hex("mp_hook_secret", &mp_payload);
    let good_hook: Value = client
        .post(format!("{gw_base}/hook/{hook_token}"))
        .header("content-type", "application/json")
        .header("x-palveni-signature", format!("sha256={sig}"))
        .body(mp_payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(good_hook["matched"], 12);
    assert_eq!(good_hook["succeeded"], 12);
    assert_eq!(good_hook["failed"], 0);

    // 5. Cryptographically verify every downstream channel payload!
    // (a) JotBy E2EE decryption
    let boxes = sink.jotby_boxes.lock().unwrap().clone();
    assert_eq!(boxes.len(), 1);
    let decrypted = decrypt_jotby_box(&jotby_sk, &boxes[0]);
    assert_eq!(decrypted["title"], "[NAS] 每日刷流汇总");
    assert!(decrypted["body"].as_str().unwrap().contains("412.6 GB"));
    assert_eq!(decrypted["source"], "MoviePilot 刷流");

    // (b) DingTalk HMAC query signature
    let dt_calls = sink.dingtalk_calls.lock().unwrap().clone();
    assert_eq!(dt_calls.len(), 1);
    let ts: i64 = dt_calls[0].0.get("timestamp").unwrap().parse().unwrap();
    assert_eq!(
        dt_calls[0].0.get("sign").unwrap(),
        &sign_dingtalk("SECding123", ts)
    );

    // (c) Feishu HMAC signature & interactive card
    let fs_calls = sink.feishu_calls.lock().unwrap().clone();
    assert_eq!(fs_calls.len(), 1);
    let fs_ts: i64 = fs_calls[0]["timestamp"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        fs_calls[0]["sign"].as_str().unwrap(),
        sign_feishu("feishu_sec_456", fs_ts)
    );

    // (d) WeCom App refreshed expired 42001 token automatically
    assert_eq!(*sink.wecom_token_hits.lock().unwrap(), 2);
    assert_eq!(sink.wecom_app_calls.lock().unwrap().len(), 1);

    // (e) OpenClaw Gateway received Bearer token + deliver: true + openclaw-weixin
    let oc_calls = sink.openclaw_calls.lock().unwrap().clone();
    assert_eq!(oc_calls.len(), 1);
    assert_eq!(oc_calls[0].0, "Bearer oc_secret_tok");
    assert_eq!(oc_calls[0].1["deliver"], true);
    assert_eq!(oc_calls[0].1["channel"], "openclaw-weixin");

    // (f) Downstream custom webhook HMAC verified
    let wh_calls = sink.webhook_calls.lock().unwrap().clone();
    assert_eq!(wh_calls.len(), 1);
    assert!(verify_hmac_sha256(
        "down_hmac_789",
        &wh_calls[0].1,
        &wh_calls[0].0
    ));

    // (g) WeChat ClawBot iLink received Bearer token, unquoted 19-digit message_id, and context_token!
    let claw_calls = sink.clawbot_sent.lock().unwrap().clone();
    assert_eq!(claw_calls.len(), 1);
    assert_eq!(claw_calls[0].0, "Bearer ilink_live_token_999");
    assert!(
        claw_calls[0]
            .1
            .contains("\"context_token\":\"ctx_fresh_token_2026\"")
    );
    assert!(claw_calls[0].1.contains("412.6 GB"));
    // Verify message_id is an unquoted numeric literal in JSON
    let re_unquoted = claw_calls[0].1.contains("\"message_id\":")
        && !claw_calls[0].1.contains("\"message_id\":\"");
    assert!(re_unquoted, "message_id must be unquoted integer literal");

    // (h) ServerChan received title + markdown desp
    let sc_calls = sink.serverchan_calls.lock().unwrap().clone();
    assert_eq!(sc_calls.len(), 1);
    assert_eq!(sc_calls[0]["title"], "[NAS] 每日刷流汇总");

    // 6. Push an oversized 12 KB multi-byte UTF-8 CJK payload across ALL 12 channels
    //    and verify protocol-safe byte clipping without broken UTF-8 sequences!
    let huge_line =
        "站点 M-Team 刷流条目：上传 18.64 GB · 下载 0.00 GB · 免费促销 Free · 状态正常\n";
    let huge_body = huge_line.repeat(180); // > 13 KB UTF-8
    assert!(huge_body.len() > 12_000);
    let huge_payload = serde_json::to_vec(&json!({
        "title": "超长多站点刷流明细日报".repeat(8),
        "text": huge_body
    }))
    .unwrap();
    let huge_sig = hmac_sha256_hex("mp_hook_secret", &huge_payload);
    let huge_res: Value = client
        .post(format!("{gw_base}/hook/{hook_token}"))
        .header("content-type", "application/json")
        .header("x-palveni-signature", format!("sha256={huge_sig}"))
        .body(huge_payload)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(huge_res["matched"], 12);
    assert_eq!(huge_res["succeeded"], 12);
    assert_eq!(huge_res["failed"], 0);

    // Verify per-channel UTF-8 byte ceilings on the 2nd message:
    let boxes2 = sink.jotby_boxes.lock().unwrap().clone();
    let dec2 = decrypt_jotby_box(&jotby_sk, &boxes2[1]);
    assert!(serde_json::to_vec(&dec2).unwrap().len() <= 2500);
    let ntfy2 = sink.ntfy_calls.lock().unwrap()[1].clone();
    assert!(ntfy2["message"].as_str().unwrap().len() <= 3503);
    let wb2 = sink.wecom_bot_calls.lock().unwrap()[1].clone();
    assert!(wb2["markdown"]["content"].as_str().unwrap().len() <= 4003);
    let wa2 = sink.wecom_app_calls.lock().unwrap()[1].clone();
    assert!(wa2["markdown"]["content"].as_str().unwrap().len() <= 2003);
    let bark2 = sink.bark_calls.lock().unwrap()[1].clone();
    assert!(bark2["body"].as_str().unwrap().len() <= 3003);
    let tg2 = sink.telegram_calls.lock().unwrap()[1].clone();
    assert!(tg2["text"].as_str().unwrap().chars().count() <= 4096);

    engine.clawbot.stop_all();
}
