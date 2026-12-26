use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

pub const DEFAULT_PORT: u16 = 7280;
pub const DEFAULT_LISTEN: &str = "0.0.0.0:7280";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PushConfig {
    /// TCP bind address for HTTP server (`0.0.0.0:7280` or `127.0.0.1:7280`).
    pub listen: String,
    /// Directory storing `push.db`, `auth.json`, and `setup.code`.
    pub data_dir: PathBuf,
    /// Optional Unix domain socket for NAS system gateway (e.g. fnOS).
    pub gateway_socket: Option<PathBuf>,
    /// Allow accessing the admin web console & `/api/*` from non-LAN public IPs.
    /// `/hook/*` and `/healthz` remain reachable regardless of this flag.
    pub allow_wan_admin: bool,
    /// Treat CGNAT `100.64.0.0/10` (Tailscale / WireGuard / NAS gateways) as local network.
    pub allow_cgnat: bool,
    /// Delivery history retention in days (`1..=365`).
    pub retention_days: u32,
    /// Optional external base URL used when displaying copy-ready webhook links.
    pub public_url: Option<String>,
}

impl Default for PushConfig {
    fn default() -> Self {
        Self {
            listen: DEFAULT_LISTEN.to_string(),
            data_dir: PathBuf::from("data"),
            gateway_socket: None,
            allow_wan_admin: false,
            allow_cgnat: true,
            retention_days: 30,
            public_url: None,
        }
    }
}

impl PushConfig {
    pub fn load(config_path: Option<&Path>) -> anyhow::Result<Self> {
        let env_path = std::env::var_os("PALVENI_PUSH_CONFIG").map(PathBuf::from);
        let chosen = config_path.map(Path::to_path_buf).or(env_path);

        let mut cfg = if let Some(path) = chosen {
            if path.exists() {
                let raw = std::fs::read_to_string(&path)
                    .with_context(|| format!("failed to read config {}", path.display()))?;
                toml::from_str::<PushConfig>(&raw)
                    .with_context(|| format!("invalid TOML in {}", path.display()))?
            } else if config_path.is_some() {
                anyhow::bail!("config file not found: {}", path.display());
            } else {
                Self::default()
            }
        } else {
            Self::default()
        };

        if let Ok(v) = std::env::var("PALVENI_PUSH_LISTEN")
            && !v.trim().is_empty()
        {
            cfg.listen = v.trim().to_string();
        }
        if let Ok(v) = std::env::var("PALVENI_PUSH_DATA_DIR")
            && !v.trim().is_empty()
        {
            cfg.data_dir = PathBuf::from(v.trim());
        }
        if let Ok(v) = std::env::var("PALVENI_PUSH_GATEWAY_SOCKET")
            && !v.trim().is_empty()
        {
            cfg.gateway_socket = Some(PathBuf::from(v.trim()));
        }
        if let Ok(v) = std::env::var("PALVENI_PUSH_ALLOW_WAN_ADMIN") {
            cfg.allow_wan_admin = matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            );
        }
        if let Ok(v) = std::env::var("PALVENI_PUSH_ALLOW_CGNAT") {
            cfg.allow_cgnat = !matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            );
        }
        if let Ok(v) = std::env::var("PALVENI_PUSH_RETENTION_DAYS")
            && let Ok(days) = v.trim().parse::<u32>()
        {
            cfg.retention_days = days.clamp(1, 365);
        }
        if let Ok(v) = std::env::var("PALVENI_PUSH_PUBLIC_URL") {
            let trimmed = v.trim().trim_end_matches('/').to_string();
            cfg.public_url = (!trimmed.is_empty()).then_some(trimmed);
        }
        cfg.retention_days = cfg.retention_days.clamp(1, 365);
        Ok(cfg)
    }

    pub fn socket_addr(&self) -> anyhow::Result<SocketAddr> {
        self.listen
            .parse::<SocketAddr>()
            .with_context(|| format!("invalid listen address `{}`", self.listen))
    }
}
