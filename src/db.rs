use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::crypto::random_token;

pub const SECRET_MASK: &str = "***";

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub config: Value,
    pub enabled: bool,
    pub status: String,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRecord {
    pub id: String,
    pub name: String,
    pub preset: String,
    pub token: String,
    pub hmac_secret: Option<String>,
    pub channel_ids: Vec<String>,
    pub title_prefix: String,
    pub keyword_filter: String,
    pub rate_limit_per_min: u32,
    pub enabled: bool,
    pub last_received_at: Option<i64>,
    pub total_received: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryRecord {
    pub id: String,
    pub source_id: Option<String>,
    pub source_name: String,
    pub channel_id: String,
    pub channel_name: String,
    pub channel_kind: String,
    pub event_title: String,
    pub event_body: String,
    pub event_level: String,
    pub event_url: Option<String>,
    pub status: String,
    pub latency_ms: i64,
    pub request_summary: Option<String>,
    pub response_summary: Option<String>,
    pub error_text: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClawbotSessionRecord {
    pub channel_id: String,
    pub status: String,
    pub base_url: String,
    pub bot_token: Option<String>,
    pub bot_user_id: Option<String>,
    pub qrcode_id: Option<String>,
    pub qrcode_content: Option<String>,
    pub qrcode_expires_at: Option<i64>,
    pub updates_buf: String,
    pub last_polled_at: Option<i64>,
    pub last_inbound_at: Option<i64>,
    pub last_error: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClawbotUserRecord {
    pub channel_id: String,
    pub user_id: String,
    pub nickname: Option<String>,
    pub context_token: String,
    pub last_inbound_at: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewStats {
    pub total_channels: usize,
    pub enabled_channels: usize,
    pub total_sources: usize,
    pub enabled_sources: usize,
    pub deliveries_24h: i64,
    pub succeeded_24h: i64,
    pub failed_24h: i64,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("failed to open SQLite database {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.migrate()?;
        Ok(db)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn migrate(&self) -> anyhow::Result<()> {
        let conn = self.lock();
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS channels (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                config_json TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                status TEXT NOT NULL DEFAULT 'idle',
                last_error TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sources (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                preset TEXT NOT NULL DEFAULT 'auto',
                token TEXT NOT NULL UNIQUE,
                hmac_secret TEXT,
                channel_ids_json TEXT NOT NULL DEFAULT '[]',
                title_prefix TEXT NOT NULL DEFAULT '',
                keyword_filter TEXT NOT NULL DEFAULT '',
                rate_limit_per_min INTEGER NOT NULL DEFAULT 60,
                enabled INTEGER NOT NULL DEFAULT 1,
                last_received_at INTEGER,
                total_received INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS deliveries (
                id TEXT PRIMARY KEY,
                source_id TEXT,
                source_name TEXT NOT NULL,
                channel_id TEXT NOT NULL,
                channel_name TEXT NOT NULL,
                channel_kind TEXT NOT NULL,
                event_title TEXT NOT NULL,
                event_body TEXT NOT NULL,
                event_level TEXT NOT NULL,
                event_url TEXT,
                status TEXT NOT NULL,
                latency_ms INTEGER NOT NULL DEFAULT 0,
                request_summary TEXT,
                response_summary TEXT,
                error_text TEXT,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_deliveries_created_at ON deliveries(created_at DESC);

            CREATE TABLE IF NOT EXISTS clawbot_sessions (
                channel_id TEXT PRIMARY KEY REFERENCES channels(id) ON DELETE CASCADE,
                status TEXT NOT NULL DEFAULT 'idle',
                base_url TEXT NOT NULL DEFAULT 'https://ilinkai.weixin.qq.com',
                bot_token TEXT,
                bot_user_id TEXT,
                qrcode_id TEXT,
                qrcode_content TEXT,
                qrcode_expires_at INTEGER,
                updates_buf TEXT NOT NULL DEFAULT '',
                last_polled_at INTEGER,
                last_inbound_at INTEGER,
                last_error TEXT,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS clawbot_users (
                channel_id TEXT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
                user_id TEXT NOT NULL,
                nickname TEXT,
                context_token TEXT NOT NULL,
                last_inbound_at INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (channel_id, user_id)
            );
            ",
        )?;
        Ok(())
    }

    pub fn list_channels(&self, mask_secrets: bool) -> anyhow::Result<Vec<ChannelRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, kind, config_json, enabled, status, last_error, created_at, updated_at
             FROM channels ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let cfg_str: String = row.get(3)?;
            let mut config: Value =
                serde_json::from_str(&cfg_str).unwrap_or(Value::Object(Map::new()));
            let kind: String = row.get(2)?;
            if mask_secrets {
                config = mask_channel_config(&kind, &config);
            }
            Ok(ChannelRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                kind,
                config,
                enabled: row.get::<_, i64>(4)? != 0,
                status: row.get(5)?,
                last_error: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_channel(
        &self,
        id_or_name: &str,
        mask_secrets: bool,
    ) -> anyhow::Result<Option<ChannelRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, kind, config_json, enabled, status, last_error, created_at, updated_at
             FROM channels WHERE id = ?1 OR name = ?1 LIMIT 1",
        )?;
        stmt.query_row(params![id_or_name], |row| {
            let cfg_str: String = row.get(3)?;
            let mut config: Value =
                serde_json::from_str(&cfg_str).unwrap_or(Value::Object(Map::new()));
            let kind: String = row.get(2)?;
            if mask_secrets {
                config = mask_channel_config(&kind, &config);
            }
            Ok(ChannelRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                kind,
                config,
                enabled: row.get::<_, i64>(4)? != 0,
                status: row.get(5)?,
                last_error: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        })
        .optional()
        .map_err(Into::into)
    }

    pub fn create_channel(
        &self,
        name: &str,
        kind: &str,
        config: &Value,
        enabled: bool,
    ) -> anyhow::Result<ChannelRecord> {
        let id = Uuid::now_v7().to_string();
        let now = now_ms();
        let cfg_json = serde_json::to_string(config)?;
        {
            let conn = self.lock();
            conn.execute(
                "INSERT INTO channels (id, name, kind, config_json, enabled, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'idle', ?6, ?6)",
                params![id, name.trim(), kind.trim(), cfg_json, i64::from(enabled), now],
            )?;
        }
        self.get_channel(&id, false)?
            .ok_or_else(|| anyhow::anyhow!("created channel missing"))
    }

    pub fn update_channel(
        &self,
        id: &str,
        name: &str,
        config: &Value,
        enabled: bool,
    ) -> anyhow::Result<ChannelRecord> {
        let existing = self
            .get_channel(id, false)?
            .ok_or_else(|| anyhow::anyhow!("channel not found"))?;
        let merged = merge_masked_config(&existing.kind, &existing.config, config);
        let cfg_json = serde_json::to_string(&merged)?;
        let now = now_ms();
        {
            let conn = self.lock();
            conn.execute(
                "UPDATE channels SET name = ?1, config_json = ?2, enabled = ?3, updated_at = ?4 WHERE id = ?5",
                params![name.trim(), cfg_json, i64::from(enabled), now, id],
            )?;
        }
        self.get_channel(id, false)?
            .ok_or_else(|| anyhow::anyhow!("updated channel missing"))
    }

    pub fn update_channel_health(
        &self,
        id: &str,
        ok: bool,
        error_text: Option<&str>,
    ) -> anyhow::Result<()> {
        let status = if ok { "healthy" } else { "error" };
        let now = now_ms();
        let conn = self.lock();
        conn.execute(
            "UPDATE channels SET status = ?1, last_error = ?2, updated_at = ?3 WHERE id = ?4",
            params![status, error_text, now, id],
        )?;
        Ok(())
    }

    pub fn delete_channel(&self, id: &str) -> anyhow::Result<bool> {
        let conn = self.lock();
        let affected = conn.execute("DELETE FROM channels WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn list_sources(&self, mask_secrets: bool) -> anyhow::Result<Vec<SourceRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, preset, token, hmac_secret, channel_ids_json, title_prefix,
                    keyword_filter, rate_limit_per_min, enabled, last_received_at, total_received,
                    created_at, updated_at
             FROM sources ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| Self::read_source_row(row, mask_secrets))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_source(&self, id: &str, mask_secrets: bool) -> anyhow::Result<Option<SourceRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, preset, token, hmac_secret, channel_ids_json, title_prefix,
                    keyword_filter, rate_limit_per_min, enabled, last_received_at, total_received,
                    created_at, updated_at
             FROM sources WHERE id = ?1",
        )?;
        stmt.query_row(params![id], |row| Self::read_source_row(row, mask_secrets))
            .optional()
            .map_err(Into::into)
    }

    pub fn get_source_by_token(&self, token: &str) -> anyhow::Result<Option<SourceRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, preset, token, hmac_secret, channel_ids_json, title_prefix,
                    keyword_filter, rate_limit_per_min, enabled, last_received_at, total_received,
                    created_at, updated_at
             FROM sources WHERE token = ?1",
        )?;
        stmt.query_row(params![token], |row| Self::read_source_row(row, false))
            .optional()
            .map_err(Into::into)
    }

    fn read_source_row(
        row: &rusqlite::Row<'_>,
        mask_secrets: bool,
    ) -> rusqlite::Result<SourceRecord> {
        let ch_str: String = row.get(5)?;
        let channel_ids: Vec<String> = serde_json::from_str(&ch_str).unwrap_or_default();
        let raw_hmac: Option<String> = row.get(4)?;
        let hmac_secret = match raw_hmac {
            Some(s) if !s.is_empty() && mask_secrets => Some(SECRET_MASK.to_string()),
            Some(s) if !s.is_empty() => Some(s),
            _ => None,
        };
        Ok(SourceRecord {
            id: row.get(0)?,
            name: row.get(1)?,
            preset: row.get(2)?,
            token: row.get(3)?,
            hmac_secret,
            channel_ids,
            title_prefix: row.get(6)?,
            keyword_filter: row.get(7)?,
            rate_limit_per_min: row.get::<_, u32>(8)?,
            enabled: row.get::<_, i64>(9)? != 0,
            last_received_at: row.get(10)?,
            total_received: row.get(11)?,
            created_at: row.get(12)?,
            updated_at: row.get(13)?,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_source(
        &self,
        name: &str,
        preset: &str,
        hmac_secret: Option<&str>,
        channel_ids: &[String],
        title_prefix: &str,
        keyword_filter: &str,
        rate_limit_per_min: u32,
        enabled: bool,
    ) -> anyhow::Result<SourceRecord> {
        let id = Uuid::now_v7().to_string();
        let token = random_token("ppk_", 24)?;
        let now = now_ms();
        let ch_json = serde_json::to_string(channel_ids)?;
        let clean_hmac = hmac_secret
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != SECRET_MASK);
        {
            let conn = self.lock();
            conn.execute(
                "INSERT INTO sources (id, name, preset, token, hmac_secret, channel_ids_json,
                    title_prefix, keyword_filter, rate_limit_per_min, enabled, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
                params![
                    id,
                    name.trim(),
                    preset.trim(),
                    token,
                    clean_hmac,
                    ch_json,
                    title_prefix.trim(),
                    keyword_filter.trim(),
                    rate_limit_per_min.clamp(1, 10_000),
                    i64::from(enabled),
                    now
                ],
            )?;
        }
        self.get_source(&id, true)?
            .ok_or_else(|| anyhow::anyhow!("created source missing"))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_source(
        &self,
        id: &str,
        name: &str,
        preset: &str,
        hmac_secret: Option<&str>,
        channel_ids: &[String],
        title_prefix: &str,
        keyword_filter: &str,
        rate_limit_per_min: u32,
        enabled: bool,
    ) -> anyhow::Result<SourceRecord> {
        let existing = self
            .get_source(id, false)?
            .ok_or_else(|| anyhow::anyhow!("source not found"))?;
        let merged_hmac = match hmac_secret {
            Some(SECRET_MASK) => existing.hmac_secret,
            Some(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            _ => None,
        };
        let ch_json = serde_json::to_string(channel_ids)?;
        let now = now_ms();
        {
            let conn = self.lock();
            conn.execute(
                "UPDATE sources SET name = ?1, preset = ?2, hmac_secret = ?3, channel_ids_json = ?4,
                    title_prefix = ?5, keyword_filter = ?6, rate_limit_per_min = ?7, enabled = ?8,
                    updated_at = ?9
                 WHERE id = ?10",
                params![
                    name.trim(),
                    preset.trim(),
                    merged_hmac,
                    ch_json,
                    title_prefix.trim(),
                    keyword_filter.trim(),
                    rate_limit_per_min.clamp(1, 10_000),
                    i64::from(enabled),
                    now,
                    id
                ],
            )?;
        }
        self.get_source(id, true)?
            .ok_or_else(|| anyhow::anyhow!("updated source missing"))
    }

    pub fn rotate_source_token(&self, id: &str) -> anyhow::Result<SourceRecord> {
        let new_token = random_token("ppk_", 24)?;
        let now = now_ms();
        {
            let conn = self.lock();
            let updated = conn.execute(
                "UPDATE sources SET token = ?1, updated_at = ?2 WHERE id = ?3",
                params![new_token, now, id],
            )?;
            if updated == 0 {
                anyhow::bail!("source not found");
            }
        }
        self.get_source(id, true)?
            .ok_or_else(|| anyhow::anyhow!("source not found"))
    }

    pub fn mark_source_received(&self, id: &str) -> anyhow::Result<()> {
        let now = now_ms();
        let conn = self.lock();
        conn.execute(
            "UPDATE sources SET last_received_at = ?1, total_received = total_received + 1 WHERE id = ?2",
            params![now, id],
        )?;
        Ok(())
    }

    pub fn delete_source(&self, id: &str) -> anyhow::Result<bool> {
        let conn = self.lock();
        let affected = conn.execute("DELETE FROM sources WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    pub fn record_delivery(&self, d: &DeliveryRecord) -> anyhow::Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO deliveries (
                id, source_id, source_name, channel_id, channel_name, channel_kind,
                event_title, event_body, event_level, event_url, status, latency_ms,
                request_summary, response_summary, error_text, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                d.id,
                d.source_id,
                d.source_name,
                d.channel_id,
                d.channel_name,
                d.channel_kind,
                d.event_title,
                d.event_body,
                d.event_level,
                d.event_url,
                d.status,
                d.latency_ms,
                d.request_summary,
                d.response_summary,
                d.error_text,
                d.created_at
            ],
        )?;
        Ok(())
    }

    pub fn list_deliveries(&self, limit: usize) -> anyhow::Result<Vec<DeliveryRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, source_id, source_name, channel_id, channel_name, channel_kind,
                    event_title, event_body, event_level, event_url, status, latency_ms,
                    request_summary, response_summary, error_text, created_at
             FROM deliveries ORDER BY created_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(
            params![i64::try_from(limit.clamp(1, 500)).unwrap_or(100)],
            |row| {
                Ok(DeliveryRecord {
                    id: row.get(0)?,
                    source_id: row.get(1)?,
                    source_name: row.get(2)?,
                    channel_id: row.get(3)?,
                    channel_name: row.get(4)?,
                    channel_kind: row.get(5)?,
                    event_title: row.get(6)?,
                    event_body: row.get(7)?,
                    event_level: row.get(8)?,
                    event_url: row.get(9)?,
                    status: row.get(10)?,
                    latency_ms: row.get(11)?,
                    request_summary: row.get(12)?,
                    response_summary: row.get(13)?,
                    error_text: row.get(14)?,
                    created_at: row.get(15)?,
                })
            },
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_delivery(&self, id: &str) -> anyhow::Result<Option<DeliveryRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, source_id, source_name, channel_id, channel_name, channel_kind,
                    event_title, event_body, event_level, event_url, status, latency_ms,
                    request_summary, response_summary, error_text, created_at
             FROM deliveries WHERE id = ?1",
        )?;
        stmt.query_row(params![id], |row| {
            Ok(DeliveryRecord {
                id: row.get(0)?,
                source_id: row.get(1)?,
                source_name: row.get(2)?,
                channel_id: row.get(3)?,
                channel_name: row.get(4)?,
                channel_kind: row.get(5)?,
                event_title: row.get(6)?,
                event_body: row.get(7)?,
                event_level: row.get(8)?,
                event_url: row.get(9)?,
                status: row.get(10)?,
                latency_ms: row.get(11)?,
                request_summary: row.get(12)?,
                response_summary: row.get(13)?,
                error_text: row.get(14)?,
                created_at: row.get(15)?,
            })
        })
        .optional()
        .map_err(Into::into)
    }

    pub fn prune_deliveries(&self, retention_days: u32) -> anyhow::Result<usize> {
        let cutoff = now_ms() - i64::from(retention_days) * 86_400_000;
        let conn = self.lock();
        let deleted = conn.execute(
            "DELETE FROM deliveries WHERE created_at < ?1",
            params![cutoff],
        )?;
        Ok(deleted)
    }

    pub fn overview_stats(&self) -> anyhow::Result<OverviewStats> {
        let since = now_ms() - 86_400_000;
        let conn = self.lock();
        let (total_channels, enabled_channels): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN enabled = 1 THEN 1 ELSE 0 END), 0) FROM channels",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (total_sources, enabled_sources): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN enabled = 1 THEN 1 ELSE 0 END), 0) FROM sources",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let (deliveries_24h, succeeded_24h, failed_24h): (i64, i64, i64) = conn.query_row(
            "SELECT COUNT(*),
                    COALESCE(SUM(CASE WHEN status = 'ok' THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN status != 'ok' THEN 1 ELSE 0 END), 0)
             FROM deliveries WHERE created_at >= ?1",
            params![since],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        Ok(OverviewStats {
            total_channels: usize::try_from(total_channels).unwrap_or(0),
            enabled_channels: usize::try_from(enabled_channels).unwrap_or(0),
            total_sources: usize::try_from(total_sources).unwrap_or(0),
            enabled_sources: usize::try_from(enabled_sources).unwrap_or(0),
            deliveries_24h,
            succeeded_24h,
            failed_24h,
        })
    }

    // ---- WeChat ClawBot (龙虾) session & user storage ----

    pub fn upsert_clawbot_qr(
        &self,
        channel_id: &str,
        base_url: &str,
        qrcode_id: &str,
        qrcode_content: &str,
        expires_at: i64,
    ) -> anyhow::Result<()> {
        let now = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO clawbot_sessions (
                channel_id, status, base_url, qrcode_id, qrcode_content, qrcode_expires_at,
                updates_buf, last_error, updated_at
             ) VALUES (?1, 'pending_qr', ?2, ?3, ?4, ?5, '', NULL, ?6)
             ON CONFLICT(channel_id) DO UPDATE SET
                status = 'pending_qr',
                base_url = excluded.base_url,
                qrcode_id = excluded.qrcode_id,
                qrcode_content = excluded.qrcode_content,
                qrcode_expires_at = excluded.qrcode_expires_at,
                last_error = NULL,
                updated_at = excluded.updated_at",
            params![
                channel_id,
                base_url,
                qrcode_id,
                qrcode_content,
                expires_at,
                now
            ],
        )?;
        Ok(())
    }

    pub fn mark_clawbot_connected(
        &self,
        channel_id: &str,
        bot_token: &str,
        base_url: Option<&str>,
    ) -> anyhow::Result<()> {
        let now = now_ms();
        let conn = self.lock();
        conn.execute(
            "UPDATE clawbot_sessions
             SET status = 'connected',
                 bot_token = ?1,
                 base_url = COALESCE(?2, base_url),
                 qrcode_id = NULL,
                 qrcode_content = NULL,
                 qrcode_expires_at = NULL,
                 last_error = NULL,
                 updated_at = ?3
             WHERE channel_id = ?4",
            params![bot_token, base_url, now, channel_id],
        )?;
        conn.execute(
            "UPDATE channels SET status = 'healthy', last_error = NULL, updated_at = ?1 WHERE id = ?2",
            params![now, channel_id],
        )?;
        Ok(())
    }

    pub fn update_clawbot_poll(
        &self,
        channel_id: &str,
        updates_buf: Option<&str>,
        bot_user_id: Option<&str>,
        inbound_at: Option<i64>,
        error: Option<&str>,
        expired: bool,
    ) -> anyhow::Result<()> {
        let now = now_ms();
        let conn = self.lock();
        if expired {
            conn.execute(
                "UPDATE clawbot_sessions SET status = 'expired', last_error = ?1, updated_at = ?2 WHERE channel_id = ?3",
                params![error, now, channel_id],
            )?;
            conn.execute(
                "UPDATE channels SET status = 'error', last_error = ?1, updated_at = ?2 WHERE id = ?3",
                params![error, now, channel_id],
            )?;
            return Ok(());
        }
        conn.execute(
            "UPDATE clawbot_sessions
             SET updates_buf = COALESCE(?1, updates_buf),
                 bot_user_id = COALESCE(?2, bot_user_id),
                 last_inbound_at = COALESCE(?3, last_inbound_at),
                 last_polled_at = ?4,
                 last_error = ?5,
                 updated_at = ?4
             WHERE channel_id = ?6",
            params![updates_buf, bot_user_id, inbound_at, now, error, channel_id],
        )?;
        Ok(())
    }

    pub fn disconnect_clawbot(&self, channel_id: &str) -> anyhow::Result<()> {
        let now = now_ms();
        let conn = self.lock();
        conn.execute(
            "UPDATE clawbot_sessions
             SET status = 'idle', bot_token = NULL, qrcode_id = NULL, qrcode_content = NULL,
                 updates_buf = '', updated_at = ?1
             WHERE channel_id = ?2",
            params![now, channel_id],
        )?;
        Ok(())
    }

    pub fn get_clawbot_session(
        &self,
        channel_id: &str,
    ) -> anyhow::Result<Option<ClawbotSessionRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT channel_id, status, base_url, bot_token, bot_user_id, qrcode_id, qrcode_content,
                    qrcode_expires_at, updates_buf, last_polled_at, last_inbound_at, last_error, updated_at
             FROM clawbot_sessions WHERE channel_id = ?1",
        )?;
        stmt.query_row(params![channel_id], |row| {
            Ok(ClawbotSessionRecord {
                channel_id: row.get(0)?,
                status: row.get(1)?,
                base_url: row.get(2)?,
                bot_token: row.get(3)?,
                bot_user_id: row.get(4)?,
                qrcode_id: row.get(5)?,
                qrcode_content: row.get(6)?,
                qrcode_expires_at: row.get(7)?,
                updates_buf: row.get(8)?,
                last_polled_at: row.get(9)?,
                last_inbound_at: row.get(10)?,
                last_error: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_clawbot_user(
        &self,
        channel_id: &str,
        user_id: &str,
        nickname: Option<&str>,
        context_token: &str,
        inbound_at: i64,
    ) -> anyhow::Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO clawbot_users (channel_id, user_id, nickname, context_token, last_inbound_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(channel_id, user_id) DO UPDATE SET
                nickname = COALESCE(excluded.nickname, clawbot_users.nickname),
                context_token = excluded.context_token,
                last_inbound_at = excluded.last_inbound_at",
            params![channel_id, user_id, nickname, context_token, inbound_at],
        )?;
        Ok(())
    }

    pub fn list_clawbot_users(&self, channel_id: &str) -> anyhow::Result<Vec<ClawbotUserRecord>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT channel_id, user_id, nickname, context_token, last_inbound_at, created_at
             FROM clawbot_users WHERE channel_id = ?1 ORDER BY last_inbound_at DESC",
        )?;
        let rows = stmt.query_map(params![channel_id], |row| {
            Ok(ClawbotUserRecord {
                channel_id: row.get(0)?,
                user_id: row.get(1)?,
                nickname: row.get(2)?,
                context_token: row.get(3)?,
                last_inbound_at: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn lookup_clawbot_recipient(
        &self,
        channel_id: &str,
        preferred_user_id: Option<&str>,
    ) -> anyhow::Result<Option<ClawbotUserRecord>> {
        let users = self.list_clawbot_users(channel_id)?;
        if let Some(pref) = preferred_user_id.map(str::trim).filter(|s| !s.is_empty())
            && let Some(found) = users.iter().find(|u| u.user_id == pref)
        {
            return Ok(Some(found.clone()));
        }
        Ok(users.into_iter().next())
    }
}

const SECRET_KEYS: &[&str] = &[
    "address",
    "corpsecret",
    "signSecret",
    "botToken",
    "hookToken",
    "deviceKey",
    "sendKey",
    "token",
    "authToken",
    "webhookUrl",
];

pub fn mask_channel_config(kind: &str, cfg: &Value) -> Value {
    let Some(obj) = cfg.as_object() else {
        return cfg.clone();
    };
    let mut out = obj.clone();
    for &key in SECRET_KEYS {
        if let Some(Value::String(s)) = out.get(key)
            && !s.is_empty()
        {
            let should_mask = match key {
                "address" => kind == "jotby",
                "webhookUrl" => matches!(kind, "wecom_bot" | "dingtalk_bot" | "feishu_bot"),
                _ => true,
            };
            if should_mask {
                out.insert(key.to_string(), Value::String(SECRET_MASK.to_string()));
            }
        }
    }
    Value::Object(out)
}

pub fn merge_masked_config(kind: &str, old_cfg: &Value, new_cfg: &Value) -> Value {
    let (Some(old_obj), Some(new_obj)) = (old_cfg.as_object(), new_cfg.as_object()) else {
        return new_cfg.clone();
    };
    let mut merged = new_obj.clone();
    for &key in SECRET_KEYS {
        if let Some(Value::String(val)) = merged.get(key)
            && val == SECRET_MASK
            && let Some(prev) = old_obj.get(key)
        {
            merged.insert(key.to_string(), prev.clone());
        }
    }
    let _ = kind;
    Value::Object(merged)
}
