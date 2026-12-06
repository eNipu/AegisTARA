//! Bounded execution queue with per-request timeouts and `Retry-After` handling
//! (INT-03, R4).

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;

use super::ConnectorError;

/// Default maximum concurrent connector operations.
pub const DEFAULT_MAX_INFLIGHT: usize = 8;

/// Default maximum total attempts per operation (initial + retries).
pub const DEFAULT_MAX_ATTEMPTS: usize = 3;

/// Default per-attempt timeout.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Default ceiling for `Retry-After` waits so a hostile server cannot stall a worker.
pub const DEFAULT_MAX_RETRY_AFTER: Duration = Duration::from_secs(30);

/// Retry and timeout policy for connector calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Maximum attempts including the first call (at least 1).
    pub max_attempts: usize,
    /// Base delay when a retryable response omits `Retry-After`.
    pub base_backoff: Duration,
    /// Upper bound on any single `Retry-After` wait.
    pub max_retry_after: Duration,
    /// Timeout applied to each individual attempt.
    pub request_timeout: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: DEFAULT_MAX_ATTEMPTS,
            base_backoff: Duration::from_millis(200),
            max_retry_after: DEFAULT_MAX_RETRY_AFTER,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
        }
    }
}

/// Outcome of one attempt inside [`BoundedQueue::execute`].
#[derive(Debug)]
pub enum AttemptOutcome<T> {
    /// Completed successfully.
    Done(T),
    /// Retryable rate-limit or transient server failure, with optional `Retry-After`.
    Retry {
        /// Parsed `Retry-After` duration, if the remote sent one.
        retry_after: Option<Duration>,
        /// HTTP status code if available (e.g. 429 or 503).
        status: Option<u16>,
        /// Short diagnostic detail.
        detail: String,
    },
    /// Non-retryable failure.
    Fatal(ConnectorError),
}

/// Parses an HTTP `Retry-After` header value in delta-seconds, clamped to `max`.
#[must_use]
pub fn parse_retry_after(header: Option<&str>, max: Duration) -> Option<Duration> {
    let raw = header?.trim();
    let secs = raw.parse::<u64>().ok()?;
    Some(Duration::from_secs(secs).min(max))
}

/// Bounded concurrency queue for outbound connector requests.
///
/// When `max_inflight` slots are busy, new submissions fail immediately with
/// [`ConnectorError::QueueFull`] instead of queueing unboundedly in memory.
#[derive(Clone, Debug)]
pub struct BoundedQueue {
    slots: Arc<Semaphore>,
    policy: RetryPolicy,
}

impl BoundedQueue {
    /// Creates a queue allowing at most `max_inflight` concurrent operations.
    #[must_use]
    pub fn new(max_inflight: usize, policy: RetryPolicy) -> Self {
        Self {
            slots: Arc::new(Semaphore::new(max_inflight.max(1))),
            policy,
        }
    }

    /// Returns the retry policy.
    #[must_use]
    pub const fn policy(&self) -> RetryPolicy {
        self.policy
    }

    /// Runs `operation` within a bounded slot, applying per-attempt timeouts and
    /// `Retry-After` backoff on retryable outcomes.
    ///
    /// # Errors
    ///
    /// Returns [`ConnectorError::QueueFull`] when all slots are busy,
    /// [`ConnectorError::Timeout`] if an attempt times out,
    /// [`ConnectorError::RateLimited`] if retries are exhausted on HTTP 429, or
    /// the underlying [`ConnectorError`].
    pub async fn execute<T, F, Fut>(&self, mut operation: F) -> Result<T, ConnectorError>
    where
        F: FnMut(usize) -> Fut,
        Fut: Future<Output = AttemptOutcome<T>>,
    {
        let _permit = self
            .slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| ConnectorError::QueueFull)?;
        let attempts = self.policy.max_attempts.max(1);
        for attempt in 1..=attempts {
            let outcome = tokio::time::timeout(self.policy.request_timeout, operation(attempt))
                .await
                .map_err(|_| ConnectorError::Timeout)?;
            match outcome {
                AttemptOutcome::Done(value) => return Ok(value),
                AttemptOutcome::Fatal(err) => return Err(err),
                AttemptOutcome::Retry {
                    retry_after,
                    status,
                    detail,
                } => {
                    if attempt == attempts {
                        if status == Some(429) {
                            return Err(ConnectorError::RateLimited { retry_after });
                        }
                        return Err(ConnectorError::Remote {
                            status: status.unwrap_or(503),
                            detail,
                        });
                    }
                    let delay = retry_after
                        .unwrap_or_else(|| {
                            let shift =
                                u32::try_from(attempt.saturating_sub(1)).unwrap_or(4).min(4);
                            self.policy.base_backoff.saturating_mul(1_u32 << shift)
                        })
                        .min(self.policy.max_retry_after);
                    if !delay.is_zero() {
                        tokio::time::sleep(delay).await;
                    }
                }
            }
        }
        Err(ConnectorError::Timeout)
    }
}
