use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _};
use serde::{Deserialize, Serialize};

use crate::crypto::{constant_time_eq, generate_setup_code, random_token};
use crate::db::now_ms;

pub const MIN_PASSWORD_CHARS: usize = 8;
const SETUP_CODE_TTL_MS: i64 = 24 * 3600 * 1000;
const SESSION_IDLE: Duration = Duration::from_secs(60 * 60);
const SESSION_MAX: Duration = Duration::from_secs(12 * 3600);
const REMEMBERED_MAX: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_ATTEMPTS_PER_IP: u32 = 6;
const ATTEMPT_WINDOW: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthDisk {
    password_hash: Option<String>,
    setup_code: Option<String>,
    setup_expires_at: Option<i64>,
    updated_at: i64,
}

#[derive(Debug, Clone)]
struct SessionEntry {
    created_at: Instant,
    last_seen: Instant,
    remembered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthFailure {
    InvalidCredentials,
    TooManyAttempts,
    PasswordTooShort,
    AlreadyInitialized,
    NotInitialized,
}

impl AuthFailure {
    pub fn message(&self) -> &'static str {
        match self {
            Self::InvalidCredentials => "密码或初始化码错误",
            Self::TooManyAttempts => "尝试次数过多，请 15 分钟后再试",
            Self::PasswordTooShort => "密码长度至少需要 8 位字符",
            Self::AlreadyInitialized => "管理员密码已初始化，请直接登录",
            Self::NotInitialized => "尚未设置管理员密码，请先使用初始化码完成设置",
        }
    }
}

#[derive(Clone)]
pub struct WebAuth {
    auth_path: PathBuf,
    state: Arc<Mutex<AuthState>>,
}

struct AuthState {
    disk: AuthDisk,
    sessions: HashMap<String, SessionEntry>,
    attempts: HashMap<IpAddr, Vec<Instant>>,
}

impl WebAuth {
    pub fn open(data_dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(data_dir)
            .with_context(|| format!("failed to create data_dir {}", data_dir.display()))?;
        let auth_path = data_dir.join("web-auth.json");
        let mut disk: AuthDisk = if auth_path.exists() {
            let raw = std::fs::read_to_string(&auth_path)
                .with_context(|| format!("failed to read {}", auth_path.display()))?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            AuthDisk::default()
        };

        // Optional headless bootstrap via PALVENI_PUSH_ADMIN_PASSWORD if uninitialized.
        if disk.password_hash.is_none()
            && let Ok(env_pw) = std::env::var("PALVENI_PUSH_ADMIN_PASSWORD")
            && env_pw.trim().chars().count() >= MIN_PASSWORD_CHARS
        {
            disk.password_hash = Some(hash_password(env_pw.trim())?);
            disk.setup_code = None;
            disk.setup_expires_at = None;
            disk.updated_at = now_ms();
            write_private_json(&auth_path, &disk)?;
        }

        if disk.password_hash.is_none() {
            let expired = disk
                .setup_expires_at
                .map(|exp| exp <= now_ms())
                .unwrap_or(true);
            if disk.setup_code.is_none() || expired {
                disk.setup_code = Some(generate_setup_code()?);
                disk.setup_expires_at = Some(now_ms() + SETUP_CODE_TTL_MS);
                disk.updated_at = now_ms();
                write_private_json(&auth_path, &disk)?;
            }
        }

        Ok(Self {
            auth_path,
            state: Arc::new(Mutex::new(AuthState {
                disk,
                sessions: HashMap::new(),
                attempts: HashMap::new(),
            })),
        })
    }

    pub fn is_initialized(&self) -> bool {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.disk.password_hash.is_some()
    }

    /// Returns the active one-time setup code (generating a fresh one if needed when uninitialized).
    pub fn ensure_setup_code(&self, force_rotate: bool) -> anyhow::Result<Option<String>> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.disk.password_hash.is_some() && !force_rotate {
            return Ok(None);
        }
        let expired = st
            .disk
            .setup_expires_at
            .map(|exp| exp <= now_ms())
            .unwrap_or(true);
        if force_rotate || st.disk.setup_code.is_none() || expired {
            st.disk.setup_code = Some(generate_setup_code()?);
            st.disk.setup_expires_at = Some(now_ms() + SETUP_CODE_TTL_MS);
            if force_rotate {
                st.disk.password_hash = None;
                st.sessions.clear();
            }
            st.disk.updated_at = now_ms();
            write_private_json(&self.auth_path, &st.disk)?;
        }
        Ok(st.disk.setup_code.clone())
    }

    pub fn reset_password_direct(&self, new_password: &str) -> anyhow::Result<()> {
        if new_password.chars().count() < MIN_PASSWORD_CHARS {
            anyhow::bail!("password must be at least {MIN_PASSWORD_CHARS} characters");
        }
        let hashed = hash_password(new_password)?;
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.disk.password_hash = Some(hashed);
        st.disk.setup_code = None;
        st.disk.setup_expires_at = None;
        st.disk.updated_at = now_ms();
        st.sessions.clear();
        write_private_json(&self.auth_path, &st.disk)?;
        Ok(())
    }

    pub fn setup(
        &self,
        peer_ip: IpAddr,
        setup_code: &str,
        new_password: &str,
        remember: bool,
    ) -> Result<String, AuthFailure> {
        if new_password.chars().count() < MIN_PASSWORD_CHARS {
            return Err(AuthFailure::PasswordTooShort);
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if Self::rate_limited(&mut st, peer_ip) {
            return Err(AuthFailure::TooManyAttempts);
        }
        if st.disk.password_hash.is_some() {
            return Err(AuthFailure::AlreadyInitialized);
        }
        let normalized_input = normalize_code(setup_code);
        let valid_code = st
            .disk
            .setup_code
            .as_deref()
            .map(normalize_code)
            .filter(|_| {
                st.disk
                    .setup_expires_at
                    .map(|exp| exp > now_ms())
                    .unwrap_or(false)
            });

        let matched = valid_code
            .as_deref()
            .map(|expected| {
                !expected.is_empty()
                    && constant_time_eq(expected.as_bytes(), normalized_input.as_bytes())
            })
            .unwrap_or(false);

        if !matched {
            Self::record_failure(&mut st, peer_ip);
            return Err(AuthFailure::InvalidCredentials);
        }

        let hashed = hash_password(new_password).map_err(|_| AuthFailure::InvalidCredentials)?;
        st.disk.password_hash = Some(hashed);
        st.disk.setup_code = None;
        st.disk.setup_expires_at = None;
        st.disk.updated_at = now_ms();
        let _ = write_private_json(&self.auth_path, &st.disk);
        st.attempts.remove(&peer_ip);
        Ok(Self::issue_session(&mut st, remember))
    }

    pub fn login(
        &self,
        peer_ip: IpAddr,
        password: &str,
        remember: bool,
    ) -> Result<String, AuthFailure> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if Self::rate_limited(&mut st, peer_ip) {
            return Err(AuthFailure::TooManyAttempts);
        }
        let Some(stored_hash) = st.disk.password_hash.clone() else {
            return Err(AuthFailure::NotInitialized);
        };
        if !verify_password(&stored_hash, password) {
            Self::record_failure(&mut st, peer_ip);
            return Err(AuthFailure::InvalidCredentials);
        }
        st.attempts.remove(&peer_ip);
        Ok(Self::issue_session(&mut st, remember))
    }

    pub fn change_password(
        &self,
        current_password: &str,
        new_password: &str,
        keep_token: Option<&str>,
    ) -> Result<(), AuthFailure> {
        if new_password.chars().count() < MIN_PASSWORD_CHARS {
            return Err(AuthFailure::PasswordTooShort);
        }
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(stored_hash) = st.disk.password_hash.clone() else {
            return Err(AuthFailure::NotInitialized);
        };
        if !verify_password(&stored_hash, current_password) {
            return Err(AuthFailure::InvalidCredentials);
        }
        let hashed = hash_password(new_password).map_err(|_| AuthFailure::InvalidCredentials)?;
        st.disk.password_hash = Some(hashed);
        st.disk.updated_at = now_ms();
        let _ = write_private_json(&self.auth_path, &st.disk);
        st.sessions
            .retain(|k, _| keep_token.map(|t| t == k).unwrap_or(false));
        Ok(())
    }

    pub fn verify_session(&self, token: &str) -> bool {
        let now = Instant::now();
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.sessions.retain(|_, entry| {
            let max_age = if entry.remembered {
                REMEMBERED_MAX
            } else {
                SESSION_MAX
            };
            let within_max = now.duration_since(entry.created_at) < max_age;
            let within_idle =
                entry.remembered || now.duration_since(entry.last_seen) < SESSION_IDLE;
            within_max && within_idle
        });
        if let Some(entry) = st.sessions.get_mut(token) {
            entry.last_seen = now;
            true
        } else {
            false
        }
    }

    pub fn logout(&self, token: &str) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.sessions.remove(token);
    }

    fn issue_session(st: &mut AuthState, remember: bool) -> String {
        let tok = random_token("pps_", 32).unwrap_or_else(|_| uuid::Uuid::new_v4().to_string());
        let now = Instant::now();
        st.sessions.insert(
            tok.clone(),
            SessionEntry {
                created_at: now,
                last_seen: now,
                remembered: remember,
            },
        );
        tok
    }

    fn rate_limited(st: &mut AuthState, ip: IpAddr) -> bool {
        let now = Instant::now();
        let list = st.attempts.entry(ip).or_default();
        list.retain(|&t| now.duration_since(t) < ATTEMPT_WINDOW);
        list.len() >= (MAX_ATTEMPTS_PER_IP as usize)
    }

    fn record_failure(st: &mut AuthState, ip: IpAddr) {
        st.attempts.entry(ip).or_default().push(Instant::now());
    }
}

fn normalize_code(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn hash_password(password: &str) -> anyhow::Result<String> {
    let hash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|e| anyhow::anyhow!("argon2 hash failed: {e}"))?;
    Ok(hash.to_string())
}

fn verify_password(phc: &str, password: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(phc) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

fn write_private_json<T: Serialize>(path: &Path, val: &T) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    let data = serde_json::to_vec_pretty(val)?;
    #[cfg(unix)]
    {
        use std::io::Write as _;
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, &data)?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}
