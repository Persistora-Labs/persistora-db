//! OIDC / OAuth 2.0 bearer authentication (ADR 0016, docs/AUTHENTICATION.md) against a
//! real database and a local JWKS endpoint:
//! - a JWT reaches an agent only through an admin-created binding of (issuer, subject);
//!   token claims never choose a tenant or agent;
//! - signature, issuer, audience, expiry and algorithm are enforced; unbound, revoked,
//!   disabled and under-scoped identities are refused (401 / 403 with RFC 6750
//!   challenges) and audited without content or raw subjects;
//! - keys rotate through the JWKS with a bounded refresh on unknown key ids;
//! - binding administration is admin-only, tenant-closed, unique and limited to
//!   configured issuers; API keys keep working.
//!
//! Database-backed (PostgreSQL + pgvector).

use axum::Json;
use axum::routing::get;
use jsonwebtoken::jwk::{Jwk, JwkSet};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use persistora_auth::oidc::{IssuerConfig, OidcConfig};
use persistora_client::Client;
use persistora_core::Role;
use persistora_core::api::*;
use persistora_tests::*;
use serde_json::{Value, json};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const AUD: &str = "https://persistora.example.test";

/// PKCS#8 DER for an Ed25519 key from a fixed seed (built at run time: no private key
/// is committed).
fn ed25519(seed: u8) -> EncodingKey {
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    der.extend([seed; 32]);
    EncodingKey::from_ed_der(&der)
}

fn jwk(key: &EncodingKey, kid: &str) -> Jwk {
    let mut j = Jwk::from_encoding_key(key, Algorithm::EdDSA).expect("public key");
    j.common.key_id = Some(kid.into());
    j
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// A local identity provider: serves a replaceable JWKS and signs tokens.
struct Idp {
    issuer: String,
    keys: Arc<RwLock<JwkSet>>,
    _task: tokio::task::JoinHandle<()>,
}

impl Idp {
    async fn start(initial: Vec<Jwk>) -> Self {
        let keys = Arc::new(RwLock::new(JwkSet { keys: initial }));
        let served = keys.clone();
        let app = axum::Router::new().route(
            "/realms/agents/certs",
            get(move || {
                let k = served.read().unwrap().clone();
                async move { Json(k) }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            issuer: format!("http://{addr}/realms/agents"),
            keys,
            _task: task,
        }
    }

    fn config(&self, resource: Option<&str>) -> OidcConfig {
        OidcConfig {
            issuers: vec![IssuerConfig {
                issuer: self.issuer.clone(),
                jwks_uri: format!("{}/certs", self.issuer),
                audiences: vec![AUD.into()],
                required_scopes: vec!["persistora".into()],
                algorithms: vec!["EdDSA".into()],
                leeway_seconds: 0,
            }],
            jwks_cache_seconds: 600,
            jwks_min_refresh_seconds: 1,
            resource: resource.map(str::to_owned),
            // Loopback JWKS over HTTP: test-only settings.
            allow_private_networks: true,
            allow_insecure_http: true,
        }
    }

    fn claims(&self, sub: &str) -> Value {
        json!({"iss": self.issuer, "aud": AUD, "sub": sub, "exp": now() + 300,
               "iat": now(), "scope": "openid persistora"})
    }
}

fn sign(key: &EncodingKey, kid: &str, claims: &Value) -> String {
    let mut h = Header::new(Algorithm::EdDSA);
    h.kid = Some(kid.into());
    jsonwebtoken::encode(&h, claims, key).expect("sign")
}

fn bearer(ts: &TestServer, token: &str) -> Client {
    Client::new(&ts.base).unwrap().with_api_key(token)
}

async fn raw_me(ts: &TestServer, token: &str) -> reqwest::Response {
    reqwest::Client::new()
        .get(format!("{}/v1/agents/me", ts.base))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
}

fn status(e: persistora_client::ClientError) -> (u16, String) {
    match e {
        persistora_client::ClientError::Api { status, code, .. } => (status, code),
        other => panic!("unexpected error {other}"),
    }
}

async fn create_agent(admin: &Client, role: Role) -> CreateAgentResponse {
    admin
        .create_agent(&CreateAgentRequest {
            name: unique("agent"),
            role,
            rate_limit_per_minute: None,
            query_timeout_ms: None,
        })
        .await
        .expect("create agent")
}

async fn bind(admin: &Client, agent: Uuid, issuer: &str, subject: &str) -> AgentIdentity {
    admin
        .create_agent_identity(
            agent,
            &CreateAgentIdentityRequest {
                issuer: issuer.into(),
                subject: subject.into(),
            },
        )
        .await
        .expect("bind identity")
}

async fn oidc_denials(ts: &TestServer, tenant: Option<Uuid>, since: i64) -> Vec<Value> {
    // Denial audits are written asynchronously.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let rows: Vec<(Value,)> = sqlx::query_as(
        "SELECT details FROM audit_events WHERE action = 'auth.oidc' AND outcome = 'denied' \
         AND tenant_id IS NOT DISTINCT FROM $1 AND id > $2 ORDER BY id",
    )
    .bind(tenant)
    .bind(since)
    .fetch_all(ts.store.pool())
    .await
    .unwrap();
    rows.into_iter().map(|r| r.0).collect()
}

async fn last_audit_id(ts: &TestServer) -> i64 {
    sqlx::query_scalar::<_, Option<i64>>("SELECT max(id) FROM audit_events")
        .fetch_one(ts.store.pool())
        .await
        .unwrap()
        .unwrap_or(0)
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn bound_tokens_authenticate_and_everything_else_is_refused() {
    let key = ed25519(11);
    let idp = Idp::start(vec![jwk(&key, "k1")]).await;
    let ts = start_with(Options {
        oidc: Some(idp.config(Some(AUD))),
        ..Options::default()
    })
    .await;
    let (admin, _) = new_tenant_with_key(&ts).await;
    let me = admin.whoami().await.unwrap();
    let writer = create_agent(&admin, Role::Writer).await;
    let sub = unique("svc");

    // Unbound: 401 with an RFC 6750 / RFC 9728 challenge, audited without a tenant and
    // without the raw subject.
    let since = last_audit_id(&ts).await;
    let token = sign(&key, "k1", &idp.claims(&sub));
    let r = raw_me(&ts, &token).await;
    assert_eq!(r.status(), 401);
    let challenge = r.headers()["www-authenticate"].to_str().unwrap().to_owned();
    assert!(challenge.contains("error=\"invalid_token\""), "{challenge}");
    assert!(
        challenge.contains(
            "resource_metadata=\"https://persistora.example.test/.well-known/oauth-protected-resource\""
        ),
        "{challenge}"
    );
    let denied = oidc_denials(&ts, None, since).await;
    assert!(
        denied
            .iter()
            .any(|d| d["reason"] == "unmapped_identity" && d["issuer"] == idp.issuer.as_str()),
        "{denied:?}"
    );
    assert!(
        !serde_json::to_string(&denied).unwrap().contains(&sub),
        "audit must not contain the raw subject"
    );

    // Bound: the token acts as exactly that agent. A tenant claim is ignored.
    let identity = bind(&admin, writer.agent.id, &idp.issuer, &sub).await;
    assert_eq!(identity.agent_id, writer.agent.id);
    let mut claims = idp.claims(&sub);
    claims["tenant_id"] = json!(Uuid::new_v4());
    claims["agent_id"] = json!(me.id);
    let agent = bearer(&ts, &sign(&key, "k1", &claims))
        .whoami()
        .await
        .expect("bound token authenticates");
    assert_eq!(agent.id, writer.agent.id);
    assert_eq!(agent.tenant_id, me.tenant_id);
    assert_eq!(agent.role, Role::Writer);
    // It can do what a writer can, and no more.
    let jwt = bearer(&ts, &sign(&key, "k1", &idp.claims(&sub)));
    jwt.create_memory(&CreateMemoryRequest {
        memory_type: persistora_core::MemoryType::Semantic,
        content: "written with an OIDC token".into(),
        ..Default::default()
    })
    .await
    .expect("writer can write");
    assert_eq!(
        status(jwt.list_agents(None, None).await.unwrap_err()).0,
        403
    );

    // Token checks: audience, expiry, not-before, issuer, signature, algorithm.
    let mut bad = Vec::new();
    let mut c = idp.claims(&sub);
    c["aud"] = json!("https://other.example.test");
    bad.push(("audience", sign(&key, "k1", &c)));
    let mut c = idp.claims(&sub);
    c["exp"] = json!(now() - 5);
    bad.push(("expired", sign(&key, "k1", &c)));
    let mut c = idp.claims(&sub);
    c["nbf"] = json!(now() + 600);
    bad.push(("not yet valid", sign(&key, "k1", &c)));
    let mut c = idp.claims(&sub);
    c["iss"] = json!("https://unknown.example.test");
    bad.push(("issuer", sign(&key, "k1", &c)));
    bad.push(("foreign key", sign(&ed25519(99), "k1", &idp.claims(&sub))));
    let hs = jsonwebtoken::encode(
        &Header::new(Algorithm::HS256),
        &idp.claims(&sub),
        &EncodingKey::from_secret(b"0123456789abcdef0123456789abcdef").unwrap(),
    )
    .unwrap();
    bad.push(("hs256", hs));
    let mut c = idp.claims(&sub);
    c.as_object_mut().unwrap().remove("exp");
    bad.push(("no exp", sign(&key, "k1", &c)));
    for (what, token) in &bad {
        let r = raw_me(&ts, token).await;
        assert_eq!(r.status(), 401, "{what}");
        assert!(
            r.headers()["www-authenticate"]
                .to_str()
                .unwrap()
                .contains("invalid_token"),
            "{what}"
        );
    }

    // Missing scope: 403 insufficient_scope, audited in the tenant.
    let since = last_audit_id(&ts).await;
    let mut c = idp.claims(&sub);
    c["scope"] = json!("openid");
    let r = raw_me(&ts, &sign(&key, "k1", &c)).await;
    assert_eq!(r.status(), 403);
    let challenge = r.headers()["www-authenticate"].to_str().unwrap();
    assert!(
        challenge.contains("error=\"insufficient_scope\"")
            && challenge.contains("scope=\"persistora\""),
        "{challenge}"
    );
    let denied = oidc_denials(&ts, Some(me.tenant_id), since).await;
    assert!(
        denied.iter().any(|d| d["reason"] == "insufficient_scope"
            && d["missing_scopes"] == json!(["persistora"])
            && d["identity_id"] == json!(identity.id)),
        "{denied:?}"
    );
    // An `scp` array works as well as a `scope` string.
    let mut c = idp.claims(&sub);
    c.as_object_mut().unwrap().remove("scope");
    c["scp"] = json!(["persistora"]);
    assert_eq!(raw_me(&ts, &sign(&key, "k1", &c)).await.status(), 200);

    // Disabled agent: refused at once; re-enabled: accepted again.
    let token = sign(&key, "k1", &idp.claims(&sub));
    let set_disabled = |d: bool| UpdateAgentRequest {
        disabled: Some(d),
        ..Default::default()
    };
    admin
        .update_agent(writer.agent.id, &set_disabled(true))
        .await
        .unwrap();
    assert_eq!(raw_me(&ts, &token).await.status(), 401);
    admin
        .update_agent(writer.agent.id, &set_disabled(false))
        .await
        .unwrap();
    assert_eq!(raw_me(&ts, &token).await.status(), 200);

    // Revoked binding: refused at once, even with a still-valid token.
    let revoked = admin
        .revoke_agent_identity(writer.agent.id, identity.id)
        .await
        .unwrap();
    assert!(revoked.revoked_at.is_some());
    assert_eq!(raw_me(&ts, &token).await.status(), 401);
    // Idempotent; the history stays listed.
    admin
        .revoke_agent_identity(writer.agent.id, identity.id)
        .await
        .unwrap();
    let listed = admin.list_agent_identities(writer.agent.id).await.unwrap();
    assert_eq!(listed.identities.len(), 1);
    assert!(listed.identities[0].revoked_at.is_some());

    // API keys keep working next to OIDC.
    assert_eq!(admin.whoami().await.unwrap().id, me.id);
    // A garbage bearer is a plain 401.
    assert_eq!(raw_me(&ts, "not-a-token").await.status(), 401);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn signing_keys_rotate_through_the_jwks() {
    let (old, new) = (ed25519(21), ed25519(22));
    let idp = Idp::start(vec![jwk(&old, "old")]).await;
    let ts = start_with(Options {
        oidc: Some(idp.config(None)),
        ..Options::default()
    })
    .await;
    let (admin, _) = new_tenant_with_key(&ts).await;
    let agent = create_agent(&admin, Role::Reader).await;
    let sub = unique("rot");
    bind(&admin, agent.agent.id, &idp.issuer, &sub).await;

    assert_eq!(
        raw_me(&ts, &sign(&old, "old", &idp.claims(&sub)))
            .await
            .status(),
        200
    );
    // The provider publishes a new key next to the old one; a token with the new key id
    // triggers a (rate-limited) refresh.
    idp.keys.write().unwrap().keys.push(jwk(&new, "new"));
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let fresh = sign(&new, "new", &idp.claims(&sub));
    assert_eq!(raw_me(&ts, &fresh).await.status(), 200);
    // The old key is retired: after the next refresh its tokens fail.
    idp.keys
        .write()
        .unwrap()
        .keys
        .retain(|k| k.common.key_id.as_deref() == Some("new"));
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    // An unknown key id forces the refresh that drops "old".
    let unknown = sign(&ed25519(23), "unknown", &idp.claims(&sub));
    assert_eq!(raw_me(&ts, &unknown).await.status(), 401);
    assert_eq!(
        raw_me(&ts, &sign(&old, "old", &idp.claims(&sub)))
            .await
            .status(),
        401
    );
    assert_eq!(raw_me(&ts, &fresh).await.status(), 200);
    // Unknown key ids cannot make the server hammer the provider: within the minimum
    // refresh interval they fail without a fetch, and valid tokens keep working.
    for i in 0..20u8 {
        let t = sign(&ed25519(100 + i), &format!("random-{i}"), &idp.claims(&sub));
        assert_eq!(raw_me(&ts, &t).await.status(), 401);
    }
    assert_eq!(raw_me(&ts, &fresh).await.status(), 200);
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn identity_bindings_are_admin_only_tenant_closed_and_unique() {
    let key = ed25519(31);
    let idp = Idp::start(vec![jwk(&key, "k")]).await;
    let ts = start_with(Options {
        oidc: Some(idp.config(Some(AUD))),
        ..Options::default()
    })
    .await;
    let (a_admin, a_key) = new_tenant_with_key(&ts).await;
    let (b_admin, _) = new_tenant_with_key(&ts).await;
    let a_agent = create_agent(&a_admin, Role::Writer).await;
    let b_agent = create_agent(&b_admin, Role::Writer).await;
    let a_writer = Client::new(&ts.base)
        .unwrap()
        .with_api_key(a_agent.api_key.clone());
    let sub = unique("svc");
    let req = |issuer: &str, subject: &str| CreateAgentIdentityRequest {
        issuer: issuer.into(),
        subject: subject.into(),
    };

    // Non-admins cannot bind, list or revoke.
    let e = a_writer
        .create_agent_identity(a_agent.agent.id, &req(&idp.issuer, &sub))
        .await
        .unwrap_err();
    assert_eq!(status(e).0, 403);
    assert_eq!(
        status(
            a_writer
                .list_agent_identities(a_agent.agent.id)
                .await
                .unwrap_err()
        )
        .0,
        403
    );

    // Another tenant's agent does not exist for this admin.
    let e = b_admin
        .create_agent_identity(a_agent.agent.id, &req(&idp.issuer, &sub))
        .await
        .unwrap_err();
    assert_eq!(status(e).0, 404);
    assert_eq!(
        status(
            b_admin
                .list_agent_identities(a_agent.agent.id)
                .await
                .unwrap_err()
        )
        .0,
        404
    );

    // Only configured issuers; malformed input is rejected.
    for (issuer, subject, code) in [
        (
            "https://evil.example.test",
            sub.as_str(),
            "issuer_not_trusted",
        ),
        (idp.issuer.as_str(), "", "invalid_request"),
        (idp.issuer.as_str(), "a\u{0}b", "invalid_request"),
        ("not a url", sub.as_str(), "invalid_request"),
    ] {
        let e = a_admin
            .create_agent_identity(a_agent.agent.id, &req(issuer, subject))
            .await
            .unwrap_err();
        let (s, c) = status(e);
        assert_eq!(s, 400, "{issuer} {subject:?}");
        if code == "issuer_not_trusted" {
            assert_eq!(c, code);
        }
    }
    // Unknown fields (e.g. an attempt to pick the tenant) are rejected.
    let r = reqwest::Client::new()
        .post(format!(
            "{}/v1/agents/{}/identities",
            ts.base, a_agent.agent.id
        ))
        .bearer_auth(&a_key)
        .json(&json!({"issuer": idp.issuer, "subject": sub, "tenant_id": Uuid::new_v4()}))
        .send()
        .await
        .unwrap();
    assert!(r.status() == 400 || r.status() == 422, "{}", r.status());

    // One active binding per (issuer, subject) across all tenants.
    let first = bind(&a_admin, a_agent.agent.id, &idp.issuer, &sub).await;
    let e = b_admin
        .create_agent_identity(b_agent.agent.id, &req(&idp.issuer, &sub))
        .await
        .unwrap_err();
    assert_eq!(status(e), (409, "identity_taken".into()));
    // Revoking in the wrong tenant is a 404 and changes nothing.
    let e = b_admin
        .revoke_agent_identity(b_agent.agent.id, first.id)
        .await
        .unwrap_err();
    assert_eq!(status(e).0, 404);
    let e = b_admin
        .revoke_agent_identity(a_agent.agent.id, first.id)
        .await
        .unwrap_err();
    assert_eq!(status(e).0, 404);
    let token = sign(&key, "k", &idp.claims(&sub));
    assert_eq!(
        bearer(&ts, &token).whoami().await.unwrap().id,
        a_agent.agent.id
    );
    // After revocation the subject can be bound elsewhere, and then acts there.
    a_admin
        .revoke_agent_identity(a_agent.agent.id, first.id)
        .await
        .unwrap();
    bind(&b_admin, b_agent.agent.id, &idp.issuer, &sub).await;
    assert_eq!(
        bearer(&ts, &token).whoami().await.unwrap().id,
        b_agent.agent.id
    );

    // Binding changes are audited (ids only).
    let rows: Vec<(String, Value)> = sqlx::query_as(
        "SELECT action, details FROM audit_events WHERE tenant_id = $1 \
         AND action LIKE 'agent.identity.%' ORDER BY id",
    )
    .bind(a_admin.whoami().await.unwrap().tenant_id)
    .fetch_all(ts.store.pool())
    .await
    .unwrap();
    let actions: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert!(actions.contains(&"agent.identity.create"), "{actions:?}");
    assert!(actions.contains(&"agent.identity.revoke"), "{actions:?}");
    assert!(
        !serde_json::to_string(&rows).unwrap().contains(&sub),
        "audit must not contain the subject"
    );

    // Protected resource metadata (RFC 9728) is public and lists the issuer.
    let meta: Value = reqwest::get(format!("{}/.well-known/oauth-protected-resource", ts.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(meta["resource"], AUD);
    assert_eq!(meta["authorization_servers"], json!([idp.issuer]));
    assert_eq!(meta["scopes_supported"], json!(["persistora"]));
}

#[tokio::test]
#[ignore = "requires PostgreSQL+pgvector (PERSISTORA_TEST_DATABASE_URL)"]
async fn without_oidc_jwts_and_bindings_are_refused() {
    let ts = start().await;
    let (admin, _) = new_tenant_with_key(&ts).await;
    let agent = create_agent(&admin, Role::Reader).await;
    let e = admin
        .create_agent_identity(
            agent.agent.id,
            &CreateAgentIdentityRequest {
                issuer: "https://idp.example.test".into(),
                subject: "x".into(),
            },
        )
        .await
        .unwrap_err();
    assert_eq!(status(e), (400, "issuer_not_trusted".into()));
    let token = sign(
        &ed25519(41),
        "k",
        &json!({"iss": "https://idp.example.test", "aud": AUD, "sub": "x", "exp": now() + 60}),
    );
    assert_eq!(raw_me(&ts, &token).await.status(), 401);
    let r = reqwest::get(format!("{}/.well-known/oauth-protected-resource", ts.base))
        .await
        .unwrap();
    assert_eq!(r.status(), 404);
}
