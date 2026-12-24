use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub struct MetricsRegistry {
    started_at: Instant,
    in_flight: AtomicU64,
    duration_ms_sum: AtomicU64,
    duration_ms_count: AtomicU64,
    requests_total: Mutex<HashMap<(String, String, u16), u64>>,
}

static REGISTRY: OnceLock<MetricsRegistry> = OnceLock::new();

pub fn global() -> &'static MetricsRegistry {
    REGISTRY.get_or_init(|| MetricsRegistry {
        started_at: Instant::now(),
        in_flight: AtomicU64::new(0),
        duration_ms_sum: AtomicU64::new(0),
        duration_ms_count: AtomicU64::new(0),
        requests_total: Mutex::new(HashMap::new()),
    })
}

impl MetricsRegistry {
    pub fn inc_in_flight(&self) {
        self.in_flight.fetch_add(1, Ordering::Relaxed);
    }

    pub fn dec_in_flight(&self) {
        self.in_flight.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn in_flight_count(&self) -> u64 {
        self.in_flight.load(Ordering::Relaxed)
    }

    pub fn record(&self, method: &str, path: &str, status: u16, duration_ms: u64) {
        self.duration_ms_sum.fetch_add(duration_ms, Ordering::Relaxed);
        self.duration_ms_count.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut map) = self.requests_total.lock() {
            let key = (method.to_string(), path.to_string(), status);
            *map.entry(key).or_insert(0) += 1;
        }
    }

    pub fn render_prometheus(&self) -> String {
        let mut out = String::new();
        out.push_str("# HELP xiao_uptime_seconds Server uptime in seconds\n");
        out.push_str("# TYPE xiao_uptime_seconds gauge\n");
        out.push_str(&format!(
            "xiao_uptime_seconds {}\n",
            self.started_at.elapsed().as_secs()
        ));

        out.push_str("# HELP xiao_http_in_flight_requests Current active HTTP requests\n");
        out.push_str("# TYPE xiao_http_in_flight_requests gauge\n");
        out.push_str(&format!(
            "xiao_http_in_flight_requests {}\n",
            self.in_flight.load(Ordering::Relaxed)
        ));

        out.push_str("# HELP xiao_http_request_duration_ms_sum Total HTTP request duration in ms\n");
        out.push_str("# TYPE xiao_http_request_duration_ms_sum counter\n");
        out.push_str(&format!(
            "xiao_http_request_duration_ms_sum {}\n",
            self.duration_ms_sum.load(Ordering::Relaxed)
        ));

        out.push_str("# HELP xiao_http_request_duration_ms_count Total HTTP request count\n");
        out.push_str("# TYPE xiao_http_request_duration_ms_count counter\n");
        out.push_str(&format!(
            "xiao_http_request_duration_ms_count {}\n",
            self.duration_ms_count.load(Ordering::Relaxed)
        ));

        out.push_str("# HELP xiao_http_requests_total Total HTTP requests by method, path, status\n");
        out.push_str("# TYPE xiao_http_requests_total counter\n");
        if let Ok(map) = self.requests_total.lock() {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for ((method, path, status), count) in entries {
                out.push_str(&format!(
                    "xiao_http_requests_total{{method=\"{}\",path=\"{}\",status=\"{}\"}} {}\n",
                    method, path, status, count
                ));
            }
        }
        out
    }
}
