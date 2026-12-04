//! Portable JSON Lines export: one `POST /v1/memories` create request per memory, so an
//! export is re-imported with `persistora memory import` (`POST /v1/memories/batch`).
//!
//! What survives a round trip: type, content, metadata, user id, source, provenance,
//! confidence, importance, visibility, occurred_at, validity period, fact and
//! expires_at. What does not: ids (new ids are assigned), version history, owner (the
//! importing agent owns what it imports), relations, segments and embeddings (the
//! importing server embeds with its own provider). Each line carries the idempotency key
//! `export:<memory id>:v<version>`, so importing the same export twice with the same
//! agent creates nothing the second time.

use crate::api::CreateMemoryRequest;
use crate::model::Memory;

/// The idempotency key that ties an exported line to the memory version it came from.
pub fn export_key(m: &Memory) -> String {
    format!("export:{}:v{}", m.id, m.version)
}

/// The create request that recreates `m` (current version) on import.
pub fn export_record(m: &Memory) -> CreateMemoryRequest {
    let non_empty = |v: &serde_json::Value| match v {
        serde_json::Value::Null => None,
        serde_json::Value::Object(o) if o.is_empty() => None,
        other => Some(other.clone()),
    };
    CreateMemoryRequest {
        memory_type: m.memory_type,
        content: m.content.clone(),
        metadata: non_empty(&m.metadata),
        user_id: m.user_id.clone(),
        source: m.source.clone(),
        provenance: non_empty(&m.provenance),
        confidence: Some(m.confidence),
        importance: Some(m.importance),
        visibility: Some(m.visibility),
        occurred_at: m.occurred_at,
        valid_from: Some(m.valid_from),
        valid_to: m.valid_to,
        fact: m.fact.clone(),
        expires_at: m.expires_at,
        idempotency_key: Some(export_key(m)),
        // A faithful copy: never merge two exported memories into one on import.
        deduplicate: Some(false),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Fact, MemoryType, Visibility};
    use crate::validation::{Limits, validate_create};
    use chrono::{TimeZone, Utc};
    use serde_json::json;
    use uuid::Uuid;

    fn memory() -> Memory {
        let t = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        Memory {
            id: Uuid::from_u128(7),
            tenant_id: Uuid::from_u128(1),
            agent_id: Uuid::from_u128(2),
            user_id: Some("u-1".into()),
            memory_type: MemoryType::Semantic,
            content: "Acme renews annually".into(),
            metadata: json!({"team": "billing"}),
            embedding: Some(vec![0.1, 0.2]),
            embedding_dim: Some(2),
            embedding_model: Some("hash".into()),
            embedding_model_version: None,
            source: Some("crm".into()),
            provenance: json!({}),
            confidence: 0.8,
            importance: 0.4,
            visibility: Visibility::Tenant,
            occurred_at: Some(t),
            valid_from: t,
            valid_to: None,
            fact: Some(Fact {
                entity: "customer:acme".into(),
                attribute: "billing".into(),
                value: "annual".into(),
            }),
            expires_at: None,
            version: 3,
            created_at: t,
            updated_at: t,
            deleted_at: None,
        }
    }

    #[test]
    fn export_keeps_what_import_can_recreate() {
        let m = memory();
        let r = export_record(&m);
        assert_eq!(r.content, m.content);
        assert_eq!(r.memory_type, m.memory_type);
        assert_eq!(r.metadata, Some(json!({"team": "billing"})));
        assert_eq!(r.provenance, None, "empty provenance is omitted");
        assert_eq!(r.visibility, Some(Visibility::Tenant));
        assert_eq!(r.valid_from, Some(m.valid_from));
        assert_eq!(r.fact, m.fact);
        assert_eq!(r.embedding, None, "embeddings are never exported");
        assert_eq!(r.deduplicate, Some(false));
        assert_eq!(
            r.idempotency_key.as_deref(),
            Some("export:00000000-0000-0000-0000-000000000007:v3")
        );
        validate_create(&r, &Limits::default())
            .expect("an exported line is a valid create request");
    }

    #[test]
    fn a_line_round_trips_through_json() {
        let r = export_record(&memory());
        let line = serde_json::to_string(&r).unwrap();
        assert!(!line.contains('\n'), "one record per line");
        let back: CreateMemoryRequest = serde_json::from_str(&line).unwrap();
        assert_eq!(
            serde_json::to_value(&back).unwrap(),
            serde_json::to_value(&r).unwrap()
        );
    }
}
