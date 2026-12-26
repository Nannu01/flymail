//! Client-side pacing within Gmail's quota: 6,000 units per minute per user
//! (<https://developers.google.com/workspace/gmail/api/reference/quota>).
//!
//! Without it, a first sync spends the minute's quota in seconds and every later request
//! (opening a message included) fails until the window moves on.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;

/// Units regained per second. With a full bucket, the worst minute uses 1,200 + 60 × 80.
const PER_SECOND: f64 = 80.0;
const CAPACITY: f64 = 1200.0;
/// Units background work leaves for what the user does.
const RESERVE: f64 = 300.0;

/// Quota units of the methods Flymail calls.
pub mod cost {
    pub const PROFILE: u32 = 1;
    pub const LABEL: u32 = 1;
    pub const LABEL_WRITE: u32 = 5;
    pub const HISTORY: u32 = 2;
    pub const LIST: u32 = 5;
    /// `messages.get` with `format=metadata` or `minimal`.
    pub const GET: u32 = 20;
    pub const GET_FULL: u32 = 60;
    pub const ATTACHMENT: u32 = 20;
    pub const BATCH_MODIFY: u32 = 50;
    pub const THREAD_TRASH: u32 = 20;
    pub const SEND: u32 = 100;
    pub const DRAFT: u32 = 15;
    pub const INSERT: u32 = 25;
}

#[derive(Debug)]
struct State {
    units: f64,
    updated: Instant,
    /// Google asked to slow down: nobody sends before this.
    paused_until: Option<Instant>,
}

/// Shared by every clone of an account's client.
#[derive(Debug, Clone)]
pub struct Quota {
    state: Arc<Mutex<State>>,
}

impl Default for Quota {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                units: CAPACITY,
                updated: Instant::now(),
                paused_until: None,
            })),
        }
    }
}

impl Quota {
    /// Waits until `units` can be spent. `interactive` requests go first: they may use the
    /// reserve and run into debt, which background work then repays.
    pub async fn acquire(&self, units: u32, interactive: bool) {
        let units = f64::from(units);
        loop {
            let wait = {
                let mut s = self.state.lock().await;
                let now = Instant::now();
                s.units = (s.units + now.duration_since(s.updated).as_secs_f64() * PER_SECOND)
                    .min(CAPACITY);
                s.updated = now;
                match s.paused_until {
                    Some(until) if until > now => until - now,
                    _ => {
                        s.paused_until = None;
                        let floor = if interactive { -CAPACITY } else { RESERVE };
                        if s.units - units >= floor {
                            s.units -= units;
                            return;
                        }
                        Duration::from_secs_f64((floor + units - s.units) / PER_SECOND)
                    }
                }
            };
            tokio::time::sleep(wait.max(Duration::from_millis(10))).await;
        }
    }

    /// Stops every request of the account for `wait`, after a rate-limit answer.
    pub async fn pause(&self, wait: Duration) {
        let mut s = self.state.lock().await;
        let until = Instant::now() + wait;
        s.units = s.units.min(RESERVE);
        s.paused_until = Some(s.paused_until.map_or(until, |p| p.max(until)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn background_work_stays_within_the_minute_quota() {
        let quota = Quota::default();
        let start = Instant::now();
        let mut spent = 0;
        while start.elapsed() < Duration::from_secs(60) {
            quota.acquire(cost::GET_FULL, false).await;
            spent += cost::GET_FULL;
        }
        assert!((4800..=6000).contains(&spent), "{spent}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_user_does_not_wait_for_background_work() {
        let quota = Quota::default();
        for _ in 0..45 {
            quota.acquire(cost::GET, false).await;
        }
        let start = Instant::now();
        quota.acquire(cost::GET_FULL, true).await;
        assert!(start.elapsed() < Duration::from_millis(50));
        quota.pause(Duration::from_secs(5)).await;
        quota.acquire(cost::GET, true).await;
        assert!(start.elapsed() >= Duration::from_secs(5));
    }
}
