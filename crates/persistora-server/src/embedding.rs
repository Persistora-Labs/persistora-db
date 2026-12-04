//! Optional server-side embedding providers. Persistora never requires one: clients may
//! always supply their own embeddings. Provider output is treated as untrusted and
//! validated like client input.

use persistora_core::embedding::{HASH_MODEL_NAME, hash_embed};
use persistora_core::validation::validate_embedding;
use serde::Deserialize;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

#[derive(Debug)]
pub enum EmbedError {
    NoTokens,
    Provider(String),
}

impl std::fmt::Display for EmbedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EmbedError::NoTokens => f.write_str("text has no embeddable tokens"),
            EmbedError::Provider(m) => write!(f, "embedding provider error: {m}"),
        }
    }
}

pub type EmbedFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<f32>, EmbedError>> + Send + 'a>>;

pub trait Embedder: Send + Sync {
    /// Model identifier stored with each embedding.
    fn model(&self) -> &str;
    fn model_version(&self) -> Option<&str>;
    fn embed<'a>(&'a self, text: &'a str) -> EmbedFuture<'a>;
}

pub struct HashEmbedder {
    pub dim: usize,
    version: String,
}

impl HashEmbedder {
    pub fn new(dim: usize) -> Self {
        Self {
            dim,
            version: format!("dim{dim}"),
        }
    }
}

impl Embedder for HashEmbedder {
    fn model(&self) -> &str {
        HASH_MODEL_NAME
    }
    fn model_version(&self) -> Option<&str> {
        Some(&self.version)
    }
    fn embed<'a>(&'a self, text: &'a str) -> EmbedFuture<'a> {
        let out = hash_embed(text, self.dim).ok_or(EmbedError::NoTokens);
        Box::pin(async move { out })
    }
}

/// Any OpenAI-compatible `/embeddings` endpoint: hosted APIs, or self-hosted Ollama
/// (`http://ollama:11434/v1`), vLLM, llama.cpp server, LocalAI, TEI.
pub struct OpenAiCompatibleEmbedder {
    client: reqwest::Client,
    url: String,
    model: String,
    model_version: Option<String>,
    expected_dim: Option<usize>,
    api_key: Option<String>,
}

impl OpenAiCompatibleEmbedder {
    pub fn new(base_url: &str, model: String, api_key: Option<String>) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            client,
            url: format!("{}/embeddings", base_url.trim_end_matches('/')),
            model,
            model_version: None,
            expected_dim: None,
            api_key,
        })
    }

    /// Version label stored with every embedding (embedding-space identity).
    pub fn with_model_version(mut self, version: Option<String>) -> Self {
        self.model_version = version;
        self
    }

    /// Reject provider vectors whose dimension differs (e.g. after a model swap
    /// behind the same name), instead of silently storing a different space.
    pub fn with_expected_dim(mut self, dim: Option<usize>) -> Self {
        self.expected_dim = dim;
        self
    }
}

#[derive(Deserialize)]
struct EmbeddingsResponse {
    data: Vec<EmbeddingItem>,
}

#[derive(Deserialize)]
struct EmbeddingItem {
    embedding: Vec<f32>,
}

impl Embedder for OpenAiCompatibleEmbedder {
    fn model(&self) -> &str {
        &self.model
    }
    fn model_version(&self) -> Option<&str> {
        self.model_version.as_deref()
    }
    fn embed<'a>(&'a self, text: &'a str) -> EmbedFuture<'a> {
        Box::pin(async move {
            let mut req = self
                .client
                .post(&self.url)
                .json(&serde_json::json!({ "model": self.model, "input": text }));
            if let Some(k) = &self.api_key {
                req = req.bearer_auth(k);
            }
            let resp = req
                .send()
                .await
                .map_err(|e| EmbedError::Provider(e.without_url().to_string()))?;
            if !resp.status().is_success() {
                return Err(EmbedError::Provider(format!("HTTP {}", resp.status())));
            }
            let body: EmbeddingsResponse = resp
                .json()
                .await
                .map_err(|e| EmbedError::Provider(e.without_url().to_string()))?;
            let v = body
                .data
                .into_iter()
                .next()
                .map(|d| d.embedding)
                .ok_or_else(|| EmbedError::Provider("empty response".into()))?;
            validate_embedding("embedding", &v, 4096)
                .map_err(|e| EmbedError::Provider(e.to_string()))?;
            if let Some(d) = self.expected_dim
                && v.len() != d
            {
                return Err(EmbedError::Provider(format!(
                    "provider returned {} dimensions, expected {d}",
                    v.len()
                )));
            }
            Ok(v)
        })
    }
}

#[cfg(test)]
mod tests {
    //! The OpenAI-compatible provider against a local stub (the protocol Ollama, vLLM,
    //! llama.cpp server and hosted APIs share). No network beyond 127.0.0.1.
    use super::*;
    use axum::{Json, Router, extract::State, http::HeaderMap, http::StatusCode, routing::post};
    use std::sync::{Arc, Mutex};

    type Seen = Arc<Mutex<Vec<(Option<String>, serde_json::Value)>>>;

    /// Serves `POST /v1/embeddings` with a fixed status and body; records requests.
    async fn stub(status: u16, body: serde_json::Value) -> (String, Seen) {
        let seen: Seen = Arc::default();
        let app = Router::new()
            .route(
                "/v1/embeddings",
                post(
                    move |State(seen): State<Seen>,
                          h: HeaderMap,
                          Json(req): Json<serde_json::Value>| {
                        let body = body.clone();
                        async move {
                            let auth = h
                                .get("authorization")
                                .and_then(|v| v.to_str().ok())
                                .map(str::to_owned);
                            seen.lock().unwrap().push((auth, req));
                            (StatusCode::from_u16(status).unwrap(), Json(body))
                        }
                    },
                ),
            )
            .with_state(seen.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (format!("http://{addr}/v1/"), seen)
    }

    fn vector(n: usize) -> serde_json::Value {
        serde_json::json!({ "object": "list", "data": [{ "object": "embedding", "index": 0,
            "embedding": (0..n).map(|i| i as f32 / n as f32 + 0.1).collect::<Vec<_>>() }],
            "model": "nomic-embed-text" })
    }

    #[tokio::test]
    async fn sends_the_openai_request_and_returns_the_vector() {
        let (url, seen) = stub(200, vector(8)).await;
        let e =
            OpenAiCompatibleEmbedder::new(&url, "nomic-embed-text".into(), Some("sk-test".into()))
                .unwrap()
                .with_model_version(Some("v1.5".into()))
                .with_expected_dim(Some(8));
        let v = e.embed("Acme renewed annually").await.unwrap();
        assert_eq!(v.len(), 8);
        assert_eq!(
            (e.model(), e.model_version()),
            ("nomic-embed-text", Some("v1.5"))
        );
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0.as_deref(), Some("Bearer sk-test"));
        assert_eq!(
            seen[0].1,
            serde_json::json!({ "model": "nomic-embed-text", "input": "Acme renewed annually" })
        );
    }

    #[tokio::test]
    async fn no_key_means_no_authorization_header() {
        // Ollama and most self-hosted servers need no key.
        let (url, seen) = stub(200, vector(4)).await;
        let e = OpenAiCompatibleEmbedder::new(&url, "m".into(), None).unwrap();
        e.embed("x").await.unwrap();
        assert_eq!(seen.lock().unwrap()[0].0, None);
    }

    #[tokio::test]
    async fn untrusted_provider_output_is_rejected() {
        // Wrong dimension (a model swapped behind the same name).
        let (url, _) = stub(200, vector(6)).await;
        let e = OpenAiCompatibleEmbedder::new(&url, "m".into(), None)
            .unwrap()
            .with_expected_dim(Some(8));
        let err = e.embed("x").await.unwrap_err().to_string();
        assert!(err.contains("6 dimensions, expected 8"), "{err}");
        // Empty data, empty vector, over-long vector, malformed body.
        for body in [
            serde_json::json!({ "data": [] }),
            serde_json::json!({ "data": [{ "embedding": [] }] }),
            vector(4097),
            serde_json::json!({ "error": "model not found" }),
            serde_json::json!({ "data": [{ "embedding": ["a", "b"] }] }),
        ] {
            let (url, _) = stub(200, body.clone()).await;
            let e = OpenAiCompatibleEmbedder::new(&url, "m".into(), None).unwrap();
            assert!(
                matches!(e.embed("x").await, Err(EmbedError::Provider(_))),
                "accepted {body}"
            );
        }
    }

    #[tokio::test]
    async fn provider_errors_do_not_leak_the_key_or_url() {
        let (url, _) = stub(401, serde_json::json!({ "error": "bad key sk-secret-123" })).await;
        let e =
            OpenAiCompatibleEmbedder::new(&url, "m".into(), Some("sk-secret-123".into())).unwrap();
        let err = e.embed("x").await.unwrap_err().to_string();
        assert_eq!(err, "embedding provider error: HTTP 401 Unauthorized");
        // Connection failure: the message omits the URL (which may carry credentials).
        let e = OpenAiCompatibleEmbedder::new("http://user:pw@127.0.0.1:1/v1", "m".into(), None)
            .unwrap();
        let err = e.embed("x").await.unwrap_err().to_string();
        assert!(!err.contains("pw") && !err.contains("127.0.0.1"), "{err}");
    }
}
