//! Background expiry: tombstones memories whose `expires_at` has passed. Reads already
//! exclude expired memories, so the reaper only affects history and storage; a delay
//! never exposes expired data.

use crate::AppState;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

const BATCH: i64 = 500;
/// Upper bound on batches per pass (500 x 40 = 20,000 memories per interval).
const MAX_BATCHES_PER_PASS: usize = 40;

pub async fn run(state: AppState, interval: Duration, mut shutdown: watch::Receiver<bool>) {
    let mut ticker = tokio::time::interval(interval);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            _ = shutdown.changed() => return,
        }
        run_once(&state, &mut shutdown).await;
    }
}

/// One reaper pass: drain due memories in batches (bounded per pass so one tick cannot
/// monopolise the pool). Safe to run concurrently on several replicas: rows are
/// claimed with `FOR UPDATE SKIP LOCKED`, and an already-tombstoned row no longer
/// matches, so each memory is expired exactly once.
async fn run_once(state: &AppState, shutdown: &mut watch::Receiver<bool>) {
    let m = &state.metrics;
    let started = Instant::now();
    let mut failed = false;
    for _ in 0..MAX_BATCHES_PER_PASS {
        if *shutdown.borrow() {
            break;
        }
        match state.store.expire_due(BATCH).await {
            Ok(n) => {
                m.expired.inc_by(n);
                if n > 0 {
                    tracing::info!(expired = n, "reaper tombstoned expired memories");
                }
                if n < BATCH as u64 {
                    break;
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "reaper run failed");
                failed = true;
                break;
            }
        }
    }
    if !failed
        && !*shutdown.borrow()
        && let Some(retention) = state.settings.event_retention
    {
        failed = !prune_events(state, retention).await;
    }
    m.reaper_duration.observe(started.elapsed().as_secs_f64());
    if failed {
        m.reaper_runs.with_label_values(&["error"]).inc();
        m.background_failures.with_label_values(&["reaper"]).inc();
    } else {
        m.reaper_runs.with_label_values(&["success"]).inc();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or_default();
        m.reaper_last_success.set(now);
    }
}

/// Change-feed retention: deletes events older than `retention`, bounded per pass like
/// expiry. Returns false on failure. Safe on several replicas (deletes are idempotent,
/// the retention horizon only moves forward).
async fn prune_events(state: &AppState, retention: Duration) -> bool {
    let Ok(age) = chrono::Duration::from_std(retention) else {
        return true;
    };
    let before = chrono::Utc::now() - age;
    match state
        .store
        .prune_events(before, BATCH * MAX_BATCHES_PER_PASS as i64)
        .await
    {
        Ok(n) => {
            state.metrics.events_pruned.inc_by(n);
            if n > 0 {
                tracing::info!(
                    pruned = n,
                    "reaper removed change-feed events past retention"
                );
            }
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "change-feed retention failed");
            false
        }
    }
}
