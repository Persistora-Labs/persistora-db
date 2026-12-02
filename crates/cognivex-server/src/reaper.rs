//! Background expiry: tombstones memories whose `expires_at` has passed. Reads already
//! exclude expired memories, so the reaper only affects history and storage; a delay
//! never exposes expired data.

use crate::AppState;
use std::time::Duration;
use tokio::sync::watch;

const BATCH: i64 = 500;

pub async fn run(state: AppState, interval: Duration, mut shutdown: watch::Receiver<bool>) {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = shutdown.changed() => return,
        }
        loop {
            match state.store.expire_due(BATCH).await {
                Ok(n) => {
                    state.metrics.expired.inc_by(n);
                    if n > 0 {
                        tracing::info!(expired = n, "reaper tombstoned expired memories");
                    }
                    if n < BATCH as u64 {
                        break;
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, "reaper run failed");
                    break;
                }
            }
        }
    }
}
