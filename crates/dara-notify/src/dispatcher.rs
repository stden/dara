//! Bounded-concurrency fan-out dispatcher with retries and an in-memory test double.

use std::{
    fmt,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::sync::Semaphore;

use crate::message::{
    ChannelName, DeliveryOutcome, Notification, Notifier, NotifyError, NotifyFuture,
};

const DEFAULT_MAX_IN_FLIGHT: usize = 8;

/// Multi-channel dispatcher supporting awaited fan-out with retries and bounded fire-and-forget spawning.
#[derive(Clone)]
pub struct FanoutDispatcher {
    notifiers: Vec<Arc<dyn Notifier>>,
    semaphore: Arc<Semaphore>,
    max_retries: usize,
    retry_delay: Duration,
}

impl fmt::Debug for FanoutDispatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let channels: Vec<&str> = self
            .notifiers
            .iter()
            .map(|n| n.channel().as_str())
            .collect();
        f.debug_struct("FanoutDispatcher")
            .field("channels", &channels)
            .field("max_retries", &self.max_retries)
            .field("retry_delay", &self.retry_delay)
            .finish()
    }
}

impl FanoutDispatcher {
    /// Construct a [`FanoutDispatcher`] targeting `notifiers`.
    #[must_use]
    pub fn new(notifiers: Vec<Arc<dyn Notifier>>) -> Self {
        Self {
            notifiers,
            semaphore: Arc::new(Semaphore::new(DEFAULT_MAX_IN_FLIGHT)),
            max_retries: 0,
            retry_delay: Duration::from_millis(50),
        }
    }

    /// Cap concurrent background delivery tasks permitted via [`Self::dispatch_background`].
    #[must_use]
    pub fn with_max_in_flight(mut self, max_in_flight: usize) -> Self {
        self.semaphore = Arc::new(Semaphore::new(max_in_flight.max(1)));
        self
    }

    /// Configure retry count and backoff delay for transient [`NotifyError::is_retryable`] errors.
    #[must_use]
    pub fn with_retries(mut self, max_retries: usize, retry_delay: Duration) -> Self {
        self.max_retries = max_retries;
        self.retry_delay = retry_delay;
        self
    }

    /// Deliver `msg` concurrently across every configured channel, awaiting all outcomes.
    pub async fn dispatch_all(&self, msg: &Notification) -> Vec<DeliveryOutcome> {
        let mut handles = Vec::with_capacity(self.notifiers.len());
        for notifier in &self.notifiers {
            let notifier = Arc::clone(notifier);
            let msg = msg.clone();
            let max_retries = self.max_retries;
            let retry_delay = self.retry_delay;
            handles.push(tokio::spawn(async move {
                deliver_with_retries(&*notifier, &msg, max_retries, retry_delay).await
            }));
        }

        let mut outcomes = Vec::with_capacity(handles.len());
        for (idx, handle) in handles.into_iter().enumerate() {
            let channel = self.notifiers[idx].channel().clone();
            let result = match handle.await {
                Ok(res) => res,
                Err(join_err) => Err(NotifyError::TaskPanicked(join_err.to_string())),
            };
            outcomes.push(DeliveryOutcome { channel, result });
        }
        outcomes
    }

    /// Enqueue fire-and-forget deliveries bounded by `max_in_flight`, returning how many tasks spawned.
    pub fn dispatch_background(&self, msg: Notification) -> usize {
        let shared_msg = Arc::new(msg);
        let mut spawned = 0usize;
        for notifier in &self.notifiers {
            let Ok(permit) = Arc::clone(&self.semaphore).try_acquire_owned() else {
                tracing::warn!(channel = %notifier.channel(), "notification delivery semaphore saturated, dropping message");
                continue;
            };
            let notifier = Arc::clone(notifier);
            let msg = Arc::clone(&shared_msg);
            let max_retries = self.max_retries;
            let retry_delay = self.retry_delay;
            tokio::spawn(async move {
                let _permit = permit;
                match deliver_with_retries(&*notifier, &msg, max_retries, retry_delay).await {
                    Ok(()) => {
                        tracing::info!(channel = %notifier.channel(), "notification delivered")
                    }
                    Err(err) => {
                        tracing::warn!(channel = %notifier.channel(), error = %err, "notification delivery failed")
                    }
                }
            });
            spawned += 1;
        }
        spawned
    }
}

async fn deliver_with_retries(
    notifier: &dyn Notifier,
    msg: &Notification,
    max_retries: usize,
    retry_delay: Duration,
) -> Result<(), NotifyError> {
    let mut attempt = 0usize;
    loop {
        match notifier.send(msg).await {
            Ok(()) => return Ok(()),
            Err(err) => {
                if attempt >= max_retries || !err.is_retryable() {
                    return Err(err);
                }
                attempt += 1;
                if !retry_delay.is_zero() {
                    tokio::time::sleep(retry_delay).await;
                }
            }
        }
    }
}

/// Deterministic in-memory [`Notifier`] test double supporting failure injection.
#[derive(Debug)]
pub struct InMemoryNotifier {
    channel: ChannelName,
    sent: Mutex<Vec<Notification>>,
    fail_remaining: Mutex<usize>,
    fail_status: u16,
}

impl InMemoryNotifier {
    /// Construct an always-succeeding recorder for `channel`.
    #[must_use]
    pub fn new(channel: ChannelName) -> Self {
        Self {
            channel,
            sent: Mutex::new(Vec::new()),
            fail_remaining: Mutex::new(0),
            fail_status: 500,
        }
    }

    /// Construct a notifier that fails its first `count` attempts with HTTP `status`.
    #[must_use]
    pub fn fail_first_n(channel: ChannelName, count: usize, status: u16) -> Self {
        Self {
            channel,
            sent: Mutex::new(Vec::new()),
            fail_remaining: Mutex::new(count),
            fail_status: status,
        }
    }

    /// Snapshot all delivered notifications recorded so far.
    #[must_use]
    pub fn recorded(&self) -> Vec<Notification> {
        self.sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Notifier for InMemoryNotifier {
    fn channel(&self) -> &ChannelName {
        &self.channel
    }

    fn send<'a>(&'a self, msg: &'a Notification) -> NotifyFuture<'a, Result<(), NotifyError>> {
        Box::pin(async move {
            let should_fail = {
                let mut guard = self
                    .fail_remaining
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if *guard > 0 {
                    *guard -= 1;
                    true
                } else {
                    false
                }
            };
            if should_fail {
                return Err(NotifyError::RemoteStatus {
                    channel: self.channel.to_string(),
                    status: self.fail_status,
                    body: "injected failure".to_string(),
                });
            }
            self.sent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(msg.clone());
            Ok(())
        })
    }
}
