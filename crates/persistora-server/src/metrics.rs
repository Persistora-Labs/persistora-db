use prometheus::{
    Encoder, Histogram, HistogramOpts, HistogramVec, IntCounter, IntCounterVec, IntGauge,
    IntGaugeVec, Opts, Registry, TextEncoder,
};

/// Prometheus metrics, all prefixed `persistora_`.
///
/// Labels are low-cardinality only: route templates (never raw paths), methods, status
/// codes, fixed enums. Never memory ids, request ids, agent ids or tenant ids.
#[derive(Clone)]
pub struct Metrics {
    registry: Registry,
    pub http_requests: IntCounterVec,
    pub http_duration: HistogramVec,
    pub http_in_flight: IntGauge,
    pub auth_failures: IntCounterVec,
    pub rate_limited: IntCounter,
    /// Requests rejected before authentication by the per-client failure limiter.
    pub preauth_rejected: IntCounter,
    pub memory_writes: IntCounterVec,
    pub memory_reads: IntCounterVec,
    pub search_results: HistogramVec,
    pub search_duration: HistogramVec,
    pub search_candidates: HistogramVec,
    pub search_vector_path: IntCounterVec,
    pub expired: IntCounter,
    /// Change-feed SSE streams open on this replica.
    pub event_streams: IntGauge,
    /// Change-feed events delivered (list and stream).
    pub events_delivered: IntCounterVec,
    /// Events removed by retention.
    pub events_pruned: IntCounter,
    /// Lifecycle apply items by action and outcome (dry runs included).
    pub lifecycle_items: IntCounterVec,
    pub reaper_runs: IntCounterVec,
    pub reaper_duration: Histogram,
    pub reaper_last_success: IntGauge,
    pub background_failures: IntCounterVec,
    pub db_pool: IntGaugeVec,
    pub db_pool_max: IntGauge,
    pub db_acquire_duration: Histogram,
    pub schema_ready: IntGauge,
    pub pgvector_supported: IntGauge,
    pub embedding_failures: IntCounter,
    pub embedding_duration: Histogram,
    pub build_info: IntGaugeVec,
}

const LATENCY_BUCKETS: [f64; 13] = [
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

fn hist(name: &str, help: &str) -> prometheus::Result<Histogram> {
    Histogram::with_opts(HistogramOpts::new(name, help).buckets(LATENCY_BUCKETS.to_vec()))
}

impl Metrics {
    pub fn new() -> prometheus::Result<Self> {
        let registry = Registry::new_custom(Some("persistora".into()), None)?;
        let http_requests = IntCounterVec::new(
            Opts::new("http_requests_total", "HTTP requests by route and status"),
            &["method", "route", "status"],
        )?;
        let http_duration = HistogramVec::new(
            HistogramOpts::new("http_request_duration_seconds", "HTTP request latency")
                .buckets(LATENCY_BUCKETS.to_vec()),
            &["method", "route"],
        )?;
        let http_in_flight = IntGauge::new("http_requests_in_flight", "Requests being served")?;
        let auth_failures = IntCounterVec::new(
            Opts::new("auth_failures_total", "Rejected authentication attempts"),
            &["reason"],
        )?;
        let rate_limited = IntCounter::new(
            "rate_limited_total",
            "Requests rejected by per-agent rate limiting (per replica)",
        )?;
        let preauth_rejected = IntCounter::new(
            "preauth_rejected_total",
            "Requests rejected before authentication after repeated failures from one client",
        )?;
        let memory_writes = IntCounterVec::new(
            Opts::new("memory_writes_total", "Memory write operations"),
            &["op", "status"],
        )?;
        let memory_reads = IntCounterVec::new(
            Opts::new("memory_reads_total", "Memory read operations"),
            &["op"],
        )?;
        let search_results = HistogramVec::new(
            HistogramOpts::new("search_results", "Results returned per search")
                .buckets(vec![0.0, 1.0, 5.0, 10.0, 25.0, 50.0, 100.0]),
            &["mode"],
        )?;
        let search_duration = HistogramVec::new(
            HistogramOpts::new(
                "search_duration_seconds",
                "Search latency including embedding and database time",
            )
            .buckets(LATENCY_BUCKETS.to_vec()),
            &["mode"],
        )?;
        let search_candidates = HistogramVec::new(
            HistogramOpts::new("search_candidates", "Candidates per search channel")
                .buckets(vec![0.0, 1.0, 10.0, 50.0, 100.0, 200.0, 400.0]),
            &["channel"],
        )?;
        let search_vector_path = IntCounterVec::new(
            Opts::new(
                "search_vector_path_total",
                "Vector channel path and reason per search (adaptive retrieval)",
            ),
            &["path", "reason"],
        )?;
        let expired = IntCounter::new(
            "memories_expired_total",
            "Memories tombstoned by the reaper",
        )?;
        let event_streams = IntGauge::new(
            "event_streams_open",
            "Change-feed SSE streams open on this replica",
        )?;
        let events_delivered = IntCounterVec::new(
            Opts::new("events_delivered_total", "Change-feed events delivered"),
            &["via"],
        )?;
        let events_pruned = IntCounter::new(
            "events_pruned_total",
            "Change-feed events removed by retention",
        )?;
        let lifecycle_items = IntCounterVec::new(
            Opts::new(
                "lifecycle_items_total",
                "Lifecycle apply items by action and outcome (dry runs included)",
            ),
            &["action", "outcome"],
        )?;
        let reaper_runs = IntCounterVec::new(
            Opts::new("reaper_runs_total", "Expiry reaper runs by outcome"),
            &["outcome"],
        )?;
        let reaper_duration = hist("reaper_run_duration_seconds", "Expiry reaper run time")?;
        let reaper_last_success = IntGauge::new(
            "reaper_last_success_timestamp_seconds",
            "Unix time of the last successful reaper run",
        )?;
        let background_failures = IntCounterVec::new(
            Opts::new(
                "background_job_failures_total",
                "Failed background job runs",
            ),
            &["job"],
        )?;
        let db_pool = IntGaugeVec::new(
            Opts::new("db_pool_connections", "Database pool connections"),
            &["state"],
        )?;
        let db_pool_max = IntGauge::new("db_pool_max_connections", "Configured pool size")?;
        let db_acquire_duration = hist(
            "db_pool_acquire_duration_seconds",
            "Time to obtain a pooled connection and begin a transaction",
        )?;
        let schema_ready = IntGauge::new(
            "schema_ready",
            "1 if every migration this binary expects is applied (last readiness check)",
        )?;
        let pgvector_supported = IntGauge::new(
            "pgvector_supported",
            "1 if pgvector is >= 0.8.0 and defines hnsw.iterative_scan (last readiness check)",
        )?;
        let embedding_failures =
            IntCounter::new("embedding_failures_total", "Embedding provider failures")?;
        let embedding_duration = hist(
            "embedding_duration_seconds",
            "Server-side embedding provider latency",
        )?;
        let build_info = IntGaugeVec::new(
            Opts::new("build_info", "Build information (value is always 1)"),
            &["version", "commit"],
        )?;
        build_info
            .with_label_values(&[env!("CARGO_PKG_VERSION"), crate::GIT_COMMIT])
            .set(1);
        for c in [
            Box::new(http_requests.clone()) as Box<dyn prometheus::core::Collector>,
            Box::new(http_duration.clone()),
            Box::new(http_in_flight.clone()),
            Box::new(auth_failures.clone()),
            Box::new(rate_limited.clone()),
            Box::new(preauth_rejected.clone()),
            Box::new(memory_writes.clone()),
            Box::new(memory_reads.clone()),
            Box::new(search_results.clone()),
            Box::new(search_duration.clone()),
            Box::new(search_candidates.clone()),
            Box::new(search_vector_path.clone()),
            Box::new(expired.clone()),
            Box::new(event_streams.clone()),
            Box::new(events_delivered.clone()),
            Box::new(events_pruned.clone()),
            Box::new(lifecycle_items.clone()),
            Box::new(reaper_runs.clone()),
            Box::new(reaper_duration.clone()),
            Box::new(reaper_last_success.clone()),
            Box::new(background_failures.clone()),
            Box::new(db_pool.clone()),
            Box::new(db_pool_max.clone()),
            Box::new(db_acquire_duration.clone()),
            Box::new(schema_ready.clone()),
            Box::new(pgvector_supported.clone()),
            Box::new(embedding_failures.clone()),
            Box::new(embedding_duration.clone()),
            Box::new(build_info.clone()),
        ] {
            registry.register(c)?;
        }
        // Process CPU, resident memory, open file descriptors (Linux only).
        #[cfg(target_os = "linux")]
        registry.register(Box::new(
            prometheus::process_collector::ProcessCollector::for_self(),
        ))?;
        Ok(Self {
            registry,
            http_requests,
            http_duration,
            http_in_flight,
            auth_failures,
            rate_limited,
            preauth_rejected,
            memory_writes,
            memory_reads,
            search_results,
            search_duration,
            search_candidates,
            search_vector_path,
            expired,
            event_streams,
            events_delivered,
            events_pruned,
            lifecycle_items,
            reaper_runs,
            reaper_duration,
            reaper_last_success,
            background_failures,
            db_pool,
            db_pool_max,
            db_acquire_duration,
            schema_ready,
            pgvector_supported,
            embedding_failures,
            embedding_duration,
            build_info,
        })
    }

    pub fn render(&self) -> String {
        let mut buf = Vec::new();
        let families = self.registry.gather();
        if TextEncoder::new().encode(&families, &mut buf).is_err() {
            return String::new();
        }
        String::from_utf8(buf).unwrap_or_default()
    }
}
