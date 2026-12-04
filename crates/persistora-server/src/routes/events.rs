//! Change feed: `GET /v1/events` (pages) and `GET /v1/events/stream` (Server-Sent
//! Events). Both deliver committed, content-free events the caller may read, at least
//! once, in commit-safe order; see docs/EVENTS.md.

use crate::AppState;
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiQuery;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::{Extension, Json};
use futures_util::Stream;
use persistora_core::api::{ErrorBody, ListEventsParams, ListEventsResponse, MemoryEvent};
use persistora_core::events::{EventPosition, EventQuery, EventStart, parse_list_events};
use persistora_storage::{Ctx, StoreError};
use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// How often an open stream re-checks that its API key is still valid (revoked keys
/// and disabled agents end the stream) and refreshes the agent's role.
const REAUTH_EVERY: Duration = Duration::from_secs(10);
/// Longest gap between `id:`-only checkpoints while the cursor advances past events
/// this agent may not read (so a reconnect does not rescan them).
const CHECKPOINT_EVERY: Duration = Duration::from_secs(15);
/// Consecutive transient read failures after which a stream ends (clients reconnect).
const MAX_FAILURES: u32 = 3;

/// One page of committed events this agent may read, oldest first.
#[utoipa::path(get, path = "/v1/events", tag = "events",
    params(ListEventsParams),
    responses(
        (status = 200, body = ListEventsResponse),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 410, description = "`cursor_expired`: events after the cursor were removed by retention", body = ErrorBody),
        (status = 429, body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn list_events(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    ApiQuery(q): ApiQuery<ListEventsParams>,
) -> ApiResult<Json<ListEventsResponse>> {
    let q = parse_list_events(&q, None)?;
    let page = st.store.list_events(&ctx, &q, Some("events.list")).await?;
    st.metrics
        .events_delivered
        .with_label_values(&["list"])
        .inc_by(page.events.len() as u64);
    Ok(Json(ListEventsResponse {
        events: page.events,
        next_cursor: page.next.encode(),
        has_more: page.has_more,
    }))
}

/// Server-Sent Events: each event's `id` is its cursor, `event` its type and `data`
/// the JSON `MemoryEvent`. Reconnect with `Last-Event-ID` (or `after`) to resume. The
/// stream ends after `PERSISTORA_EVENTS_MAX_STREAM_SECS`, on shutdown, or when the key is
/// revoked; an `error` event with a JSON `{code}` precedes an end caused by an error.
#[utoipa::path(get, path = "/v1/events/stream", tag = "events",
    params(ListEventsParams,
        ("Last-Event-ID" = Option<String>, Header, description = "Resume after this cursor (overrides `after`)")),
    responses(
        (status = 200, description = "`text/event-stream` of `MemoryEvent`s", content_type = "text/event-stream", body = String),
        (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
        (status = 410, description = "`cursor_expired`", body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 503, description = "`too_many_streams` on this replica", body = ErrorBody)),
    security(("api_key" = [])))]
pub async fn stream_events(
    State(st): State<AppState>,
    Extension(ctx): Extension<Ctx>,
    headers: HeaderMap,
    ApiQuery(q): ApiQuery<ListEventsParams>,
) -> ApiResult<(
    [(header::HeaderName, &'static str); 1],
    Sse<impl Stream<Item = Result<Event, Infallible>>>,
)> {
    let last = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty());
    let q = parse_list_events(&q, last)?;
    let permit = st
        .event_streams
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "too_many_streams",
                "this replica has reached its limit of open event streams; retry later or poll GET /v1/events",
            )
        })?;
    // The authenticated request carried a syntactically valid key; keep only its hash
    // to re-check it while the stream is open.
    let key_hash = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| persistora_auth::parse_bearer(h).ok())
        .map(persistora_auth::hash_key)
        .ok_or_else(ApiError::unauthorized)?;
    // The first page is read before the response starts, so a bad or expired cursor
    // is an HTTP error rather than an in-stream one.
    let first = st
        .store
        .list_events(&ctx, &q, Some("events.stream"))
        .await?;
    st.metrics.event_streams.inc();
    let now = Instant::now();
    let state = StreamState {
        guard: StreamGuard {
            gauge: st.metrics.event_streams.clone(),
            _permit: permit,
        },
        deadline: now + st.settings.events_max_stream,
        last_auth: now,
        last_id_sent: now,
        sent_cursor: None,
        cursor: first.next,
        has_more: first.has_more,
        pending: first.events.into(),
        failures: 0,
        q,
        ctx,
        key_hash,
        st,
        done: false,
    };
    let stream = futures_util::stream::unfold(state, |mut s| async move {
        let ev = s.next_event().await?;
        Some((Ok(ev), s))
    });
    // Reverse proxies (nginx) must pass events through as they are written.
    Ok((
        [(header::HeaderName::from_static("x-accel-buffering"), "no")],
        Sse::new(stream).keep_alive(KeepAlive::default()),
    ))
}

struct StreamGuard {
    gauge: prometheus::IntGauge,
    _permit: tokio::sync::OwnedSemaphorePermit,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        self.gauge.dec();
    }
}

struct StreamState {
    guard: StreamGuard,
    deadline: Instant,
    last_auth: Instant,
    last_id_sent: Instant,
    /// The last cursor sent as an SSE `id`.
    sent_cursor: Option<EventPosition>,
    /// Where the next read starts.
    cursor: EventPosition,
    has_more: bool,
    pending: VecDeque<MemoryEvent>,
    failures: u32,
    q: EventQuery,
    ctx: Ctx,
    key_hash: Vec<u8>,
    st: AppState,
    done: bool,
}

impl StreamState {
    /// The next SSE message, or `None` to end the stream. Reads only when the client
    /// has consumed what was already read (the body is polled as it is written), so a
    /// slow client holds at most one page in memory: backpressure, not buffering.
    async fn next_event(&mut self) -> Option<Event> {
        let _ = &self.guard;
        loop {
            if self.done {
                return None;
            }
            if let Some(ev) = self.pending.pop_front() {
                self.st
                    .metrics
                    .events_delivered
                    .with_label_values(&["stream"])
                    .inc();
                let pos = EventPosition::decode(&ev.cursor);
                self.sent_cursor = pos.or(self.sent_cursor);
                self.last_id_sent = Instant::now();
                let data = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
                let kind: String = ev.event_type.chars().filter(|c| !c.is_control()).collect();
                return Some(Event::default().id(ev.cursor).event(kind).data(data));
            }
            // Persist progress past unreadable events so a reconnect resumes there.
            if self.sent_cursor != Some(self.cursor)
                && self.last_id_sent.elapsed() >= CHECKPOINT_EVERY
            {
                self.sent_cursor = Some(self.cursor);
                self.last_id_sent = Instant::now();
                return Some(Event::default().id(self.cursor.encode()));
            }
            if self.st.draining.load(Ordering::Relaxed) || Instant::now() >= self.deadline {
                self.done = true;
                // Hand the client the newest position before closing.
                if self.sent_cursor != Some(self.cursor) {
                    return Some(Event::default().id(self.cursor.encode()));
                }
                return None;
            }
            if !self.has_more {
                let nap = self
                    .st
                    .settings
                    .events_poll_interval
                    .min(self.deadline.saturating_duration_since(Instant::now()));
                tokio::time::sleep(nap).await;
            }
            if self.last_auth.elapsed() >= REAUTH_EVERY {
                match self.st.store.principal_for_key_hash(&self.key_hash).await {
                    Ok(Some(p)) if p.agent_id == self.ctx.principal.agent_id => {
                        self.ctx.principal = p;
                        self.last_auth = Instant::now();
                    }
                    Ok(_) => {
                        self.done = true;
                        return Some(error_event("unauthorized"));
                    }
                    Err(e) => {
                        if let Some(ev) = self.failed(&e) {
                            return Some(ev);
                        }
                        continue;
                    }
                }
            }
            let mut q = self.q.clone();
            q.start = EventStart::After(self.cursor);
            match self.st.store.list_events(&self.ctx, &q, None).await {
                Ok(page) => {
                    self.failures = 0;
                    self.cursor = page.next;
                    self.has_more = page.has_more;
                    self.pending = page.events.into();
                }
                Err(e) => {
                    if let Some(ev) = self.failed(&e) {
                        return Some(ev);
                    }
                }
            }
        }
    }

    /// Records a failed read; returns the closing `error` event when the stream should
    /// end (non-transient error, or too many transient ones in a row).
    fn failed(&mut self, e: &StoreError) -> Option<Event> {
        let transient = matches!(
            e,
            StoreError::Timeout | StoreError::Unavailable | StoreError::Retryable
        );
        self.failures += 1;
        tracing::warn!(error = %e, failures = self.failures, "event stream read failed");
        if !transient || self.failures >= MAX_FAILURES {
            self.done = true;
            let code = match e {
                StoreError::Gone { code, .. } => code,
                StoreError::Timeout => "query_timeout",
                StoreError::Unavailable | StoreError::Retryable => "unavailable",
                _ => "internal",
            };
            return Some(error_event(code));
        }
        None
    }
}

fn error_event(code: &str) -> Event {
    Event::default()
        .event("error")
        .data(serde_json::json!({ "code": code }).to_string())
}
