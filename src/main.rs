use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand};
use serde_json::json;
use tokio::net::TcpListener;
use tracing::info;

use palveni_push::auth::WebAuth;
use palveni_push::config::PushConfig;
use palveni_push::db::Database;
use palveni_push::engine::PushEngine;
use palveni_push::normalize::{EventLevel, NormalizedEvent};
use palveni_push::server::{AppState, build_router};

#[derive(Debug, Parser)]
#[command(
    name = "palveni-push",
    version,
    about = "Self-hosted multi-channel notification gateway with JotBy E2EE push, WeChat ClawBot, WeCom, DingTalk & Feishu."
)]
struct Cli {
    /// Path to TOML configuration file (or set PALVENI_PUSH_CONFIG).
    #[arg(short, long, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the HTTP webhook gateway & built-in web console (default).
    Serve,
    /// Print or rotate the one-time setup code for the web console.
    SetupCode {
        /// Force generating a fresh setup code and clear the current password.
        #[arg(long)]
        reset: bool,
    },
    /// Set or replace the web console administrator password directly.
    ResetPassword {
        /// New password (at least 8 characters).
        #[arg(long)]
        password: String,
    },
    /// Send a message directly from the command line through a configured channel or JotBy URL.
    Send {
        /// Configured channel ID or name (omit to send to all enabled channels, or use --jotby-url).
        #[arg(long)]
        channel: Option<String>,
        /// Stateless direct JotBy push address (`https://push.palveni.com/p/...#...`).
        #[arg(long, env = "JOTBY_PUSH_URL")]
        jotby_url: Option<String>,
        /// Message title.
        #[arg(short, long)]
        title: String,
        /// Message body text.
        #[arg(short, long, default_value = "")]
        body: String,
        /// Source label shown in JotBy / notification header.
        #[arg(short, long, default_value = "CLI")]
        source: String,
        /// Severity level (`info`, `warn`, `error`, `critical`).
        #[arg(short, long, default_value = "info")]
        level: String,
        /// Optional jump URL.
        #[arg(long)]
        url: Option<String>,
    },
    /// Print gateway status, data paths, and channel summary.
    Status,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let cfg = PushConfig::load(cli.config.as_deref())?;

    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => run_server(cfg).await,
        Command::SetupCode { reset } => {
            let auth = WebAuth::open(&cfg.data_dir)?;
            match auth.ensure_setup_code(reset)? {
                Some(code) => {
                    println!("{code}");
                }
                None => {
                    println!(
                        "Admin password is already configured. Pass `--reset` to clear it and issue a new setup code."
                    );
                }
            }
            Ok(())
        }
        Command::ResetPassword { password } => {
            let auth = WebAuth::open(&cfg.data_dir)?;
            auth.reset_password_direct(&password)?;
            println!("Admin password updated.");
            Ok(())
        }
        Command::Send {
            channel,
            jotby_url,
            title,
            body,
            source,
            level,
            url,
        } => {
            let ev = NormalizedEvent {
                title,
                body,
                source_label: source.clone(),
                level: EventLevel::from_loose(&level),
                url,
                event_type: "cli".to_string(),
            };
            if let Some(addr) = jotby_url {
                let db = Database::open_in_memory()?;
                let engine = PushEngine::new(db.clone())?;
                let temp_ch = db.create_channel(
                    "JotBy Direct",
                    "jotby",
                    &json!({ "address": addr, "source": source }),
                    true,
                )?;
                let report = engine.dispatch_direct(&source, &[temp_ch], &ev).await?;
                if report.succeeded == 0 {
                    let err = report
                        .deliveries
                        .first()
                        .and_then(|d| d.outcome.error.clone())
                        .unwrap_or_else(|| "delivery failed".to_string());
                    anyhow::bail!("JotBy delivery failed: {err}");
                }
                println!("Delivered to JotBy.");
                return Ok(());
            }

            let db_path = cfg.data_dir.join("push.db");
            let db = Database::open(&db_path)?;
            let engine = PushEngine::new(db.clone())?;
            let targets = if let Some(ch_key) = channel {
                let ch = db
                    .get_channel(&ch_key, false)?
                    .ok_or_else(|| anyhow::anyhow!("channel `{ch_key}` not found"))?;
                vec![ch]
            } else {
                db.list_channels(false)?
                    .into_iter()
                    .filter(|c| c.enabled)
                    .collect()
            };
            if targets.is_empty() {
                anyhow::bail!("no enabled channels found");
            }
            let report = engine.dispatch_direct(&source, &targets, &ev).await?;
            println!(
                "Dispatched to {} channel(s): {} succeeded, {} failed.",
                report.matched_channels, report.succeeded, report.failed
            );
            if report.failed > 0 && report.succeeded == 0 {
                anyhow::bail!("all deliveries failed");
            }
            Ok(())
        }
        Command::Status => {
            let db_path = cfg.data_dir.join("push.db");
            let db = Database::open(&db_path)?;
            let auth = WebAuth::open(&cfg.data_dir)?;
            let stats = db.overview_stats()?;
            println!("Palveni Push v{}", env!("CARGO_PKG_VERSION"));
            println!("Listen:       {}", cfg.listen);
            println!("Data dir:     {}", cfg.data_dir.display());
            println!("Initialized:  {}", auth.is_initialized());
            println!(
                "Channels:     {} enabled / {} total",
                stats.enabled_channels, stats.total_channels
            );
            println!(
                "Sources:      {} enabled / {} total",
                stats.enabled_sources, stats.total_sources
            );
            println!(
                "24h Volume:   {} total ({} ok, {} failed)",
                stats.deliveries_24h, stats.succeeded_24h, stats.failed_24h
            );
            Ok(())
        }
    }
}

async fn run_server(cfg: PushConfig) -> anyhow::Result<()> {
    let bind_addr = cfg.socket_addr()?;
    let db_path = cfg.data_dir.join("push.db");
    let db = Database::open(&db_path)?;
    let auth = WebAuth::open(&cfg.data_dir)?;
    let engine = PushEngine::new(db.clone())?;

    engine.clawbot.restore_connected_sessions();

    if let Some(code) = auth.ensure_setup_code(false)? {
        info!("========================================================");
        info!(" First-time Web Console Setup Code: {code}");
        info!(
            " Open http://127.0.0.1:{} on your LAN to finish setup.",
            bind_addr.port()
        );
        info!("========================================================");
    }

    // Background retention cleanup every 6 hours.
    let prune_db = db.clone();
    let retention_days = cfg.retention_days;
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(6 * 3600));
        loop {
            ticker.tick().await;
            let _ = prune_db.prune_deliveries(retention_days);
        }
    });

    let cfg_arc = Arc::new(cfg);

    // Optional Unix domain socket for NAS system gateway (e.g. fnOS).
    #[cfg(unix)]
    if let Some(sock_path) = cfg_arc.gateway_socket.clone() {
        if sock_path.exists() {
            let _ = std::fs::remove_file(&sock_path);
        }
        if let Some(parent) = sock_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let uds = tokio::net::UnixListener::bind(&sock_path)?;
        let gw_router = build_router(AppState {
            config: cfg_arc.clone(),
            engine: engine.clone(),
            auth: auth.clone(),
            trusted_gateway: true,
        });
        info!("Listening on NAS gateway socket {}", sock_path.display());
        tokio::spawn(async move {
            let _ = axum::serve(uds, gw_router).await;
        });
    }

    let app = build_router(AppState {
        config: cfg_arc,
        engine: engine.clone(),
        auth,
        trusted_gateway: false,
    });

    let listener = TcpListener::bind(bind_addr).await?;
    info!("Palveni Push listening on http://{bind_addr}");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal(engine))
    .await?;
    Ok(())
}

async fn shutdown_signal(engine: PushEngine) {
    let _ = tokio::signal::ctrl_c().await;
    info!("Shutting down Palveni Push...");
    engine.clawbot.stop_all();
}
