use prometheus::{
    Encoder, HistogramOpts, HistogramVec, IntCounter, IntCounterVec, IntGaugeVec, Opts, Registry,
    TextEncoder,
};

/// Prometheus metrics. Labels are low-cardinality (route templates, not raw paths).
#[derive(Clone)]
pub struct Metrics {
    registry: Registry,
    pub http_requests: IntCounterVec,
    pub http_duration: HistogramVec,
    pub auth_failures: IntCounterVec,
    pub rate_limited: IntCounter,
    pub memory_writes: IntCounterVec,
    pub search_results: HistogramVec,
    pub expired: IntCounter,
    pub db_pool: IntGaugeVec,
}

impl Metrics {
    pub fn new() -> prometheus::Result<Self> {
        let registry = Registry::new_custom(Some("cognivex".into()), None)?;
        let http_requests = IntCounterVec::new(
            Opts::new("http_requests_total", "HTTP requests by route and status"),
            &["method", "route", "status"],
        )?;
        let http_duration = HistogramVec::new(
            HistogramOpts::new("http_request_duration_seconds", "HTTP request latency").buckets(
                vec![
                    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
                ],
            ),
            &["method", "route"],
        )?;
        let auth_failures = IntCounterVec::new(
            Opts::new("auth_failures_total", "Rejected authentication attempts"),
            &["reason"],
        )?;
        let rate_limited =
            IntCounter::new("rate_limited_total", "Requests rejected by rate limiting")?;
        let memory_writes = IntCounterVec::new(
            Opts::new("memory_writes_total", "Memory write operations"),
            &["op", "status"],
        )?;
        let search_results = HistogramVec::new(
            HistogramOpts::new("search_results", "Results returned per search")
                .buckets(vec![0.0, 1.0, 5.0, 10.0, 25.0, 50.0, 100.0]),
            &["mode"],
        )?;
        let expired = IntCounter::new(
            "memories_expired_total",
            "Memories tombstoned by the reaper",
        )?;
        let db_pool = IntGaugeVec::new(
            Opts::new("db_pool_connections", "Database pool connections"),
            &["state"],
        )?;
        for c in [
            Box::new(http_requests.clone()) as Box<dyn prometheus::core::Collector>,
            Box::new(http_duration.clone()),
            Box::new(auth_failures.clone()),
            Box::new(rate_limited.clone()),
            Box::new(memory_writes.clone()),
            Box::new(search_results.clone()),
            Box::new(expired.clone()),
            Box::new(db_pool.clone()),
        ] {
            registry.register(c)?;
        }
        Ok(Self {
            registry,
            http_requests,
            http_duration,
            auth_failures,
            rate_limited,
            memory_writes,
            search_results,
            expired,
            db_pool,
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
