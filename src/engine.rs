use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::channels::{SendOutcome, TokenCache, deliver_to_channel};
use crate::clawbot::ClawbotManager;
use crate::crypto::clip_utf8_bytes;
use crate::db::{ChannelRecord, Database, DeliveryRecord, SourceRecord, now_ms};
use crate::normalize::{EventLevel, NormalizedEvent};

#[derive(Clone, Default)]
pub struct SlidingRateLimiter {
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl SlidingRateLimiter {
    pub fn allow(&self, key: &str, max_per_minute: u32) -> bool {
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut map = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let q = map.entry(key.to_string()).or_default();
        while let Some(&front) = q.front() {
            if now.duration_since(front) > window {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= (max_per_minute.max(1) as usize) {
            return false;
        }
        q.push_back(now);
        true
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchReport {
    pub matched_channels: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub filtered: bool,
    pub deliveries: Vec<ChannelDeliverySummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelDeliverySummary {
    pub delivery_id: String,
    pub channel_id: String,
    pub channel_name: String,
    pub channel_kind: String,
    pub outcome: SendOutcome,
}

#[derive(Clone)]
pub struct PushEngine {
    pub db: Database,
    pub http: reqwest::Client,
    pub clawbot: ClawbotManager,
    pub tokens: TokenCache,
    pub limiter: SlidingRateLimiter,
}

impl PushEngine {
    pub fn new(db: Database) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("palveni-push/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        let clawbot = ClawbotManager::new(db.clone(), http.clone());
        Ok(Self {
            db,
            http,
            clawbot,
            tokens: TokenCache::default(),
            limiter: SlidingRateLimiter::default(),
        })
    }

    pub async fn dispatch_from_source(
        &self,
        source: &SourceRecord,
        mut event: NormalizedEvent,
    ) -> anyhow::Result<DispatchReport> {
        let _ = self.db.mark_source_received(&source.id);

        if !source.keyword_filter.trim().is_empty() {
            let combined = format!("{}\n{}", event.title, event.body).to_lowercase();
            let matched = source
                .keyword_filter
                .split(',')
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .any(|kw| combined.contains(&kw.to_lowercase()));
            if !matched {
                return Ok(DispatchReport {
                    matched_channels: 0,
                    succeeded: 0,
                    failed: 0,
                    filtered: true,
                    deliveries: Vec::new(),
                });
            }
        }

        if !source.title_prefix.trim().is_empty() {
            event.title = format!("{} {}", source.title_prefix.trim(), event.title.trim())
                .trim()
                .to_string();
        }

        let all_channels = self.db.list_channels(false)?;
        let targets: Vec<ChannelRecord> = all_channels
            .into_iter()
            .filter(|c| {
                c.enabled
                    && (source.channel_ids.is_empty()
                        || source.channel_ids.iter().any(|id| id == &c.id))
            })
            .collect();

        self.fan_out(Some(&source.id), &source.name, &targets, &event)
            .await
    }

    pub async fn dispatch_direct(
        &self,
        source_name: &str,
        targets: &[ChannelRecord],
        event: &NormalizedEvent,
    ) -> anyhow::Result<DispatchReport> {
        self.fan_out(None, source_name, targets, event).await
    }

    pub async fn retry_delivery(
        &self,
        delivery_id: &str,
    ) -> anyhow::Result<ChannelDeliverySummary> {
        let prev = self
            .db
            .get_delivery(delivery_id)?
            .ok_or_else(|| anyhow::anyhow!("delivery record not found"))?;
        let channel = self
            .db
            .get_channel(&prev.channel_id, false)?
            .ok_or_else(|| anyhow::anyhow!("target channel no longer exists"))?;

        let event = NormalizedEvent {
            title: prev.event_title.clone(),
            body: prev.event_body.clone(),
            source_label: prev.source_name.clone(),
            level: EventLevel::from_loose(&prev.event_level),
            url: prev.event_url.clone(),
            event_type: "retry".to_string(),
        };

        let report = self
            .fan_out(
                prev.source_id.as_deref(),
                &prev.source_name,
                &[channel],
                &event,
            )
            .await?;
        report
            .deliveries
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("retry produced no delivery"))
    }

    async fn fan_out(
        &self,
        source_id: Option<&str>,
        source_name: &str,
        targets: &[ChannelRecord],
        event: &NormalizedEvent,
    ) -> anyhow::Result<DispatchReport> {
        if targets.is_empty() {
            return Ok(DispatchReport {
                matched_channels: 0,
                succeeded: 0,
                failed: 0,
                filtered: false,
                deliveries: Vec::new(),
            });
        }

        let mut set = JoinSet::new();
        for ch in targets.iter().cloned() {
            let http = self.http.clone();
            let db = self.db.clone();
            let tokens = self.tokens.clone();
            let ev = event.clone();
            set.spawn(async move {
                let outcome = deliver_to_channel(&http, &db, &tokens, &ch, &ev).await;
                (ch, outcome)
            });
        }

        let mut summaries = Vec::with_capacity(targets.len());
        let mut succeeded = 0usize;
        let mut failed = 0usize;

        while let Some(joined) = set.join_next().await {
            let Ok((ch, outcome)) = joined else {
                continue;
            };
            if outcome.ok {
                succeeded += 1;
            } else {
                failed += 1;
            }
            let _ = self
                .db
                .update_channel_health(&ch.id, outcome.ok, outcome.error.as_deref());

            let delivery_id = Uuid::now_v7().to_string();
            let rec = DeliveryRecord {
                id: delivery_id.clone(),
                source_id: source_id.map(str::to_string),
                source_name: source_name.to_string(),
                channel_id: ch.id.clone(),
                channel_name: ch.name.clone(),
                channel_kind: ch.kind.clone(),
                event_title: clip_utf8_bytes(&event.title, 300),
                event_body: clip_utf8_bytes(&event.body, 4000),
                event_level: event.level.as_str().to_string(),
                event_url: event.url.clone(),
                status: if outcome.ok { "ok" } else { "failed" }.to_string(),
                latency_ms: outcome.latency_ms,
                request_summary: outcome.request_summary.clone(),
                response_summary: outcome.response_summary.clone(),
                error_text: outcome.error.clone(),
                created_at: now_ms(),
            };
            let _ = self.db.record_delivery(&rec);
            summaries.push(ChannelDeliverySummary {
                delivery_id,
                channel_id: ch.id,
                channel_name: ch.name,
                channel_kind: ch.kind,
                outcome,
            });
        }

        summaries.sort_by(|a, b| a.channel_name.cmp(&b.channel_name));
        Ok(DispatchReport {
            matched_channels: summaries.len(),
            succeeded,
            failed,
            filtered: false,
            deliveries: summaries,
        })
    }
}
