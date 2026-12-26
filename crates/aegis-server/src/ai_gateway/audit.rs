//! Bounded AI gateway audit log with retention (AI-05, R4).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::AiFeature;

/// Default maximum AI audit entries retained in memory.
pub const DEFAULT_MAX_AUDIT_ENTRIES: usize = 10_000;

/// Default maximum age for AI audit entries (90 days in ms).
pub const DEFAULT_MAX_AUDIT_AGE_MS: u64 = 90 * 24 * 3600 * 1000;

/// Human decision or gateway outcome recorded on an AI audit entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiDecision {
    /// Proposed to the user; awaiting human review.
    Proposed,
    /// User accepted the proposal.
    Accepted,
    /// User rejected the proposal.
    Rejected,
    /// Blocked by policy, egress rule, or disabled gateway.
    Denied,
    /// Provider or schema/citation check failed.
    Failed,
}

/// Retention limits for [`AiAuditLog`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AiAuditRetention {
    /// Maximum number of newest entries kept.
    pub max_entries: usize,
    /// Drop entries older than `now_ms - max_age_ms`.
    pub max_age_ms: u64,
}

impl Default for AiAuditRetention {
    fn default() -> Self {
        Self {
            max_entries: DEFAULT_MAX_AUDIT_ENTRIES,
            max_age_ms: DEFAULT_MAX_AUDIT_AGE_MS,
        }
    }
}

/// One AI gateway audit record (AI-05). Never stores provider API keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiAuditEntry {
    /// Monotonic entry identifier.
    pub id: u64,
    /// Timestamp in ms since Unix epoch.
    pub at_ms: u64,
    /// Requesting user subject.
    pub user: String,
    /// Requested AI feature.
    pub feature: AiFeature,
    /// Provider slug used (or empty if denied before selection).
    pub provider_id: String,
    /// Model identifier used.
    pub model: String,
    /// Canonical element references supplied in context.
    pub context_refs: Vec<String>,
    /// Bounded summary of the response or error.
    pub response_summary: String,
    /// Current outcome / human decision.
    pub decision: AiDecision,
}

struct Inner {
    next_id: u64,
    entries: VecDeque<AiAuditEntry>,
    retention: AiAuditRetention,
}

/// Thread-safe, bounded AI audit log with retention trimming.
#[derive(Clone)]
pub struct AiAuditLog {
    inner: Arc<Mutex<Inner>>,
}

impl AiAuditLog {
    /// Creates an empty audit log with `retention`.
    #[must_use]
    pub fn new(retention: AiAuditRetention) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                next_id: 1,
                entries: VecDeque::new(),
                retention,
            })),
        }
    }

    /// Appends an entry, trims to retention limits, and returns its entry ID.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &self,
        at_ms: u64,
        user: &str,
        feature: AiFeature,
        provider_id: &str,
        model: &str,
        context_refs: Vec<String>,
        response_summary: &str,
        decision: AiDecision,
    ) -> u64 {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let id = g.next_id;
        g.next_id = g.next_id.saturating_add(1);
        g.entries.push_back(AiAuditEntry {
            id,
            at_ms,
            user: truncate(user, 128),
            feature,
            provider_id: truncate(provider_id, 64),
            model: truncate(model, 128),
            context_refs: context_refs.into_iter().take(128).collect(),
            response_summary: truncate(response_summary, 512),
            decision,
        });
        trim_locked(&mut g, at_ms);
        id
    }

    /// Updates the human decision (`Accepted` / `Rejected`) on a proposal,
    /// only if it was made to `user` when one is given.
    pub fn set_decision(&self, entry_id: u64, user: Option<&str>, decision: AiDecision) -> bool {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // `Denied` and `Failed` entries showed the user nothing to decide on.
        if let Some(entry) = g.entries.iter_mut().find(|e| {
            e.id == entry_id
                && user.is_none_or(|u| e.user == truncate(u, 128))
                && !matches!(e.decision, AiDecision::Denied | AiDecision::Failed)
        }) {
            entry.decision = decision;
            true
        } else {
            false
        }
    }

    /// Trims entries older than `now_ms - max_age_ms` or beyond `max_entries`.
    pub fn trim(&self, now_ms: u64) -> usize {
        let mut g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        trim_locked(&mut g, now_ms)
    }

    /// Returns up to `limit` newest entries (newest first).
    #[must_use]
    pub fn recent(&self, limit: usize) -> Vec<AiAuditEntry> {
        let g = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        g.entries.iter().rev().take(limit).cloned().collect()
    }
}

fn trim_locked(g: &mut Inner, now_ms: u64) -> usize {
    let cutoff = now_ms.saturating_sub(g.retention.max_age_ms);
    let before = g.entries.len();
    while g.entries.front().is_some_and(|e| e.at_ms < cutoff) {
        g.entries.pop_front();
    }
    let cap = g.retention.max_entries.max(1);
    while g.entries.len() > cap {
        g.entries.pop_front();
    }
    before.saturating_sub(g.entries.len())
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}
