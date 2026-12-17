use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, Uri},
    response::Response,
    routing::post,
    Extension, Router,
};
use reqwest::{Client, Url};
use std::time::Duration;

const PATHS: [&str; 3] = ["/v1/chat/completions", "/v1/responses", "/v1/messages"];

pub fn router(max_bytes: usize) -> Result<Router, reqwest::Error> {
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(300))
        .build()?;
    let mut app = Router::new();
    for path in PATHS {
        app = app.route(path, post(forward));
    }
    Ok(app
        .layer(axum::middleware::from_fn(account))
        .layer(DefaultBodyLimit::max(max_bytes))
        .with_state(client))
}

fn destination(mut base: Url, uri: &Uri) -> Result<Url, StatusCode> {
    let path = uri.path();
    let prefix = base.path().trim_end_matches('/');
    if let Some(endpoint) = PATHS.iter().find(|p| prefix.ends_with(&p[3..])) {
        if *endpoint != path {
            return Err(StatusCode::BAD_REQUEST);
        }
        let normalized = prefix.to_owned();
        base.set_path(&normalized);
    } else {
        let suffix = if prefix.ends_with("/v1") {
            &path[3..]
        } else {
            path
        };
        base.set_path(&format!("{prefix}{suffix}"));
    }
    if let Some(query) = uri.query() {
        let reserved: std::collections::HashSet<_> =
            base.query_pairs().map(|(k, _)| k.into_owned()).collect();
        let mut merged = base.query().unwrap_or_default().to_owned();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let mut parsed = base.clone();
            parsed.set_query(Some(pair));
            if parsed
                .query_pairs()
                .any(|(k, _)| reserved.contains(k.as_ref()))
            {
                continue;
            }
            if !merged.is_empty() {
                merged.push('&')
            }
            merged.push_str(pair);
        }
        base.set_query(Some(&merged));
    }
    Ok(base)
}

#[derive(Default, Clone, serde::Serialize)]
pub struct Totals {
    #[serde(skip)]
    pub(crate) images: Option<usize>,
    #[serde(skip)]
    conversion_us: u64,
    pub requests: u64,
    pub errors: u64,
    pub puts: u64,
    pub uploaded_bytes: u64,
    pub lookups: u64,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub rules: std::collections::BTreeMap<String, Totals>,
    pub uploads: u64,
    pub hits: u64,
    pub original: u64,
    pub forwarded: u64,
    pub error: u16,
}
pub type Metrics = std::sync::Arc<std::sync::Mutex<Totals>>;
#[derive(Clone, Default)]
pub struct Live {
    pub streams: std::sync::Arc<tokio::sync::RwLock<()>>,
    pub history: history::History,
    pub blocked: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub transition: std::sync::Arc<tokio::sync::RwLock<()>>,
    pub pipeline: tokio::sync::watch::Sender<Option<Pipeline>>,
    pub metrics: Metrics,
}
impl Totals {
    fn merge(&mut self, delta: &Self) {
        self.requests += delta.requests;
        self.errors += delta.errors;
        self.puts += delta.puts;
        self.uploads += delta.uploads;
        self.uploaded_bytes += delta.uploaded_bytes;
        self.lookups += delta.lookups;
        self.hits += delta.hits;
        self.original += delta.original;
        self.forwarded += delta.forwarded;
        if delta.error != 0 {
            self.error = delta.error;
        }
    }
}
// A request owns its counters until response headers or cancellation. Parallel
// image futures run in this scope; only the owner of an actual PUT records it.
tokio::task_local! {static CURRENT: Metrics;}
pub(crate) fn storage_event(bytes: Option<usize>) {
    let _ = CURRENT.try_with(|current| {
        let mut m = current.lock().unwrap();
        if let Some(n) = bytes {
            m.uploads += 1;
            m.uploaded_bytes += n as u64;
        } else {
            m.puts += 1;
        }
    });
}
pub mod history;
struct Accounting {
    history: history::History,
    entry: history::Entry,
    id: String,
    global: Metrics,
    local: Metrics,
    status: u16,
}
impl Drop for Accounting {
    fn drop(&mut self) {
        let mut m = self.local.lock().unwrap();
        m.requests = 1;
        if self.status >= 300 {
            m.error = self.status;
        }
        m.errors = u64::from(m.error != 0);
        let mut global = self.global.lock().unwrap();
        global.rules.entry(self.id.clone()).or_default().merge(&m);
        global.merge(&m);
        drop(global);
        self.entry.status = self.status;
        self.entry.images = m.images;
        self.entry.conversion_us = m.conversion_us;
        self.entry.input = m.original;
        self.entry.output = m.forwarded;
        self.history.push(self.entry);
    }
}
async fn account(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let Some(live) = req.extensions().get::<Live>() else {
        return next.run(req).await;
    };
    let id = req
        .extensions()
        .get::<crate::config::ListenerConfig>()
        .map(|r| {
            if r.id.is_empty() {
                r.port.to_string()
            } else {
                r.id.clone()
            }
        })
        .unwrap_or_default();
    let port = req
        .extensions()
        .get::<crate::config::ListenerConfig>()
        .map_or(0, |r| r.port);
    let mut record = Accounting {
        history: live.history.clone(),
        entry: live.history.begin(port, req.uri().path()),
        id,
        global: live.metrics.clone(),
        local: Metrics::default(),
        status: 499,
    };
    let response = CURRENT.scope(record.local.clone(), next.run(req)).await;
    record.status = response.status().as_u16();
    response
}
mod pipeline;
pub use pipeline::Pipeline;

async fn forward(
    rule: Option<Extension<crate::config::ListenerConfig>>,
    pipeline: Option<Extension<Pipeline>>,
    live: Option<Extension<Live>>,
    State(client): State<Client>,
    Extension(base): Extension<Url>,
    (uri, mut headers): (Uri, HeaderMap),
    body: Bytes,
) -> Result<Response, StatusCode> {
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<std::net::SocketAddrV4>().ok());
    if host.is_none_or(|a| a.ip() != &std::net::Ipv4Addr::LOCALHOST)
        || headers.contains_key("origin")
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if !headers
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| {
            t.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
        || headers
            .get_all("content-encoding")
            .iter()
            .any(|v| v != "identity")
    {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let url = destination(base, &uri)?;
    let live = live.unwrap_or_default().0;
    let metrics = CURRENT.try_with(Clone::clone).unwrap_or_default();
    metrics.lock().unwrap().original = body.len() as u64;
    let stream_guard = live.streams.clone().read_owned().await;
    let lease = live.transition.read().await;
    use crate::config::{Conversion, FailurePolicy};
    let rule = rule.unwrap_or_default().0;
    // Listener policy can opt out, but cannot construct an unauthorized pipeline.
    let pipeline = if rule.conversion == Conversion::Off {
        None
    } else {
        if live.blocked.load(std::sync::atomic::Ordering::Acquire) {
            return Err(StatusCode::BAD_GATEWAY);
        }
        let mut current = pipeline.or_else(|| live.pipeline.borrow().clone().map(Extension));
        if let Some(Extension(images)) = &mut current {
            match rule.failure {
                FailurePolicy::Inline => images.inline = true,
                FailurePolicy::Stop => images.inline = false,
                FailurePolicy::Inherit => {}
            }
        }
        current
    };

    let started = std::time::Instant::now();
    let converted = pipeline.is_some();
    let prepared = match pipeline {
        Some(Extension(images)) => images
            .prepare(uri.path(), body, &metrics)
            .await
            .inspect_err(|e| metrics.lock().unwrap().error = e.as_u16()),
        None if crate::images::valid_object(&body) => Ok(body),
        None => Err(StatusCode::BAD_REQUEST),
    };
    {
        let mut m = metrics.lock().unwrap();

        if converted {
            m.conversion_us = started.elapsed().as_micros() as u64;
        }
        m.forwarded = prepared.as_ref().map_or(0, |b| b.len() as u64);
    }
    let body = prepared?;
    drop(lease);
    strip(&mut headers);
    for key in [
        "host",
        "content-length",
        "accept-encoding",
        "cookie",
        "forwarded",
        "x-forwarded-for",
        "x-forwarded-host",
        "x-forwarded-proto",
        "expect",
    ] {
        headers.remove(key);
    }
    let mut upstream = client
        .post(url)
        .headers(headers)
        .body(body)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                StatusCode::GATEWAY_TIMEOUT
            } else {
                StatusCode::BAD_GATEWAY
            }
        })
        .inspect_err(|e| metrics.lock().unwrap().error = e.as_u16())?;
    let code = upstream.status();
    if !code.is_success() {
        metrics.lock().unwrap().error = code.as_u16();
    }
    let mut out = std::mem::take(upstream.headers_mut());
    strip(&mut out);
    // Poll upstream only when the downstream socket requests more bytes. Dropping
    // this body on disconnect also drops the upstream response, without a pump task.
    let mut response = Response::new(Body::from_stream(futures_util::StreamExt::inspect(
        upstream.bytes_stream(),
        move |_| {
            let _ = &stream_guard;
        },
    )));
    *response.status_mut() = code;
    *response.headers_mut() = out;
    Ok(response)
}

fn strip(headers: &mut HeaderMap) {
    let nominated: Vec<_> = headers
        .get_all("connection")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|s| s.trim().to_owned())
        .collect();
    for key in nominated {
        headers.remove(key);
    }
    for key in [
        "connection",
        "proxy-connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        headers.remove(key);
    }
}
