//! Change-feed positions and request parsing (`GET /v1/events`).
//!
//! A position is `(txid, seq)`: the PostgreSQL transaction id (xid8) that wrote the
//! event and the event's sequence number. Readers only return events whose transaction
//! finished before their snapshot (see `migrations/20261207000001_memory_events.sql`),
//! so ordering by position never skips an event that commits late.

use crate::api::ListEventsParams;
use crate::error::ValidationError;
use uuid::Uuid;

/// Event types the feed emits (the `types` filter accepts only these).
pub const EVENT_TYPES: &[&str] = &[
    "memory.created",
    "memory.updated",
    "memory.deleted",
    "memory.expired",
    "memory.purged",
    "relation.created",
];

pub const DEFAULT_EVENT_PAGE: u32 = 100;
pub const MAX_EVENT_PAGE: u32 = 500;
const CURSOR_PREFIX: &str = "e1.";

/// A position in the feed. Ordered by `(txid, seq)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EventPosition {
    pub txid: u64,
    pub seq: i64,
}

impl EventPosition {
    /// Before every event.
    pub const START: Self = Self { txid: 0, seq: 0 };

    /// The opaque cursor string clients pass back as `after`.
    pub fn encode(self) -> String {
        format!("{CURSOR_PREFIX}{}.{}", self.txid, self.seq)
    }

    /// Parses a cursor produced by [`Self::encode`].
    pub fn decode(s: &str) -> Option<Self> {
        let rest = s.strip_prefix(CURSOR_PREFIX)?;
        let (t, q) = rest.split_once('.')?;
        let digits =
            |x: &str| !x.is_empty() && x.len() <= 20 && x.bytes().all(|b| b.is_ascii_digit());
        if !digits(t) || !digits(q) {
            return None;
        }
        let txid: u64 = t.parse().ok()?;
        let seq: i64 = q.parse().ok()?;
        // xid8 values used by PostgreSQL fit in i64; keep the bound explicit so the
        // value always round-trips through the database's text form.
        if txid > i64::MAX as u64 {
            return None;
        }
        Some(Self { txid, seq })
    }
}

/// Where a read starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventStart {
    /// The oldest retained event.
    Beginning,
    /// The current end of the feed (only later changes).
    Now,
    /// Strictly after this position.
    After(EventPosition),
}

/// A validated feed request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventQuery {
    pub start: EventStart,
    pub limit: u32,
    pub memory_id: Option<Uuid>,
    /// Empty = every type.
    pub types: Vec<&'static str>,
}

fn err(field: &'static str, reason: impl Into<String>) -> ValidationError {
    ValidationError::new(field, reason)
}

/// Parses an `after` value: a cursor or `now`.
pub fn parse_after(s: &str) -> Result<EventStart, ValidationError> {
    if s == "now" {
        return Ok(EventStart::Now);
    }
    EventPosition::decode(s)
        .map(EventStart::After)
        .ok_or_else(|| err("after", "must be a cursor returned by the feed, or `now`"))
}

/// Validates `GET /v1/events` parameters. `last_event_id` (the SSE `Last-Event-ID`
/// header) takes precedence over `after`.
pub fn parse_list_events(
    q: &ListEventsParams,
    last_event_id: Option<&str>,
) -> Result<EventQuery, ValidationError> {
    let limit = q.limit.unwrap_or(DEFAULT_EVENT_PAGE);
    if !(1..=MAX_EVENT_PAGE).contains(&limit) {
        return Err(err("limit", format!("must be 1..={MAX_EVENT_PAGE}")));
    }
    let start = match last_event_id.or(q.after.as_deref()) {
        None => EventStart::Beginning,
        Some(s) => parse_after(s)?,
    };
    let mut types = Vec::new();
    if let Some(t) = q.types.as_deref() {
        if t.len() > 256 {
            return Err(err("types", "is too long"));
        }
        for name in t.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let Some(known) = EVENT_TYPES.iter().find(|k| **k == name) else {
                return Err(err(
                    "types",
                    format!(
                        "unknown event type; expected one of {}",
                        EVENT_TYPES.join(", ")
                    ),
                ));
            };
            if !types.contains(known) {
                types.push(*known);
            }
        }
        if types.is_empty() {
            return Err(err("types", "must name at least one event type"));
        }
    }
    Ok(EventQuery {
        start,
        limit,
        memory_id: q.memory_id,
        types,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn cursor_round_trip_and_rejections() {
        let p = EventPosition { txid: 912, seq: 7 };
        assert_eq!(p.encode(), "e1.912.7");
        assert_eq!(EventPosition::decode("e1.912.7"), Some(p));
        for bad in [
            "",
            "912.7",
            "e1.912",
            "e1..7",
            "e1.912.",
            "e1.-1.7",
            "e1.9a.7",
            "e1.912.7.1",
            "e2.912.7",
            "e1.99999999999999999999.1",
            "e1.18446744073709551615.1",
            "e1.1.99999999999999999999",
        ] {
            assert_eq!(EventPosition::decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn positions_order_by_txid_then_seq() {
        let a = EventPosition { txid: 5, seq: 100 };
        let b = EventPosition { txid: 6, seq: 1 };
        assert!(a < b);
        assert!(EventPosition::START < a);
    }

    #[test]
    fn params_validate() {
        let q = ListEventsParams {
            after: Some("e1.3.4".into()),
            limit: Some(10),
            memory_id: None,
            types: Some("memory.created, relation.created,memory.created".into()),
        };
        let e = parse_list_events(&q, None).unwrap();
        assert_eq!(
            e.start,
            EventStart::After(EventPosition { txid: 3, seq: 4 })
        );
        assert_eq!(e.types, vec!["memory.created", "relation.created"]);
        // Last-Event-ID wins over `after`.
        let e = parse_list_events(&q, Some("now")).unwrap();
        assert_eq!(e.start, EventStart::Now);
        assert_eq!(
            parse_list_events(&ListEventsParams::default(), None)
                .unwrap()
                .start,
            EventStart::Beginning
        );
        for bad in [
            ListEventsParams {
                limit: Some(0),
                ..Default::default()
            },
            ListEventsParams {
                limit: Some(501),
                ..Default::default()
            },
            ListEventsParams {
                after: Some("garbage".into()),
                ..Default::default()
            },
            ListEventsParams {
                types: Some("memory.read".into()),
                ..Default::default()
            },
            ListEventsParams {
                types: Some(" , ".into()),
                ..Default::default()
            },
        ] {
            assert!(parse_list_events(&bad, None).is_err(), "{bad:?}");
        }
    }

    proptest! {
        #[test]
        fn any_position_round_trips(txid in 0u64..=i64::MAX as u64, seq in 0i64..) {
            let p = EventPosition { txid, seq };
            prop_assert_eq!(EventPosition::decode(&p.encode()), Some(p));
        }

        #[test]
        fn decode_never_panics(s in "\\PC{0,64}") {
            let _ = EventPosition::decode(&s);
        }
    }
}
