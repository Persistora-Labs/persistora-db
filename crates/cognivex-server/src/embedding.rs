//! Optional server-side embedding providers. Cognivex never requires one: clients may
//! always supply their own embeddings. Provider output is treated as untrusted and
//! validated like client input.

use cognivex_core::embedding::{HASH_MODEL_NAME, hash_embed};
use cognivex_core::validation::validate_embedding;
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
