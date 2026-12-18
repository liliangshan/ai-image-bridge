//! Loopback-only performance probe; never contact a model or cloud endpoint.
use ai_image_bridge::{
    cache::Cache,
    config::{
        storage::{Failure, Objects},
        Profile,
    },
    proxy::{self, Live, Pipeline},
};
use axum::{body::Bytes, http::Uri, Extension, Router};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::Url;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::{Instant, SystemTime},
};
#[derive(Clone, Default)]
struct Storage(Arc<Mutex<(usize, usize)>>);
impl Objects for Storage {
    async fn upload(&self, _: &str, data: &[u8], _: &str) -> Result<(), Failure> {
        let mut counts = self.0.lock().unwrap();
        counts.0 += 1;
        counts.1 += data.len();
        Ok(())
    }
    fn sign(&self, key: &str, _: SystemTime) -> Result<Url, Failure> {
        Ok(Url::parse(&format!("https://fixture.invalid/{key}?sig=mock")).unwrap())
    }
    async fn head(
        &self,
        _: &str,
    ) -> Result<Option<ai_image_bridge::config::storage::Metadata>, Failure> {
        panic!("unexpected HEAD")
    }
    async fn verify(&self, _: Url, _: &[u8]) -> Result<(), Failure> {
        panic!("unexpected GET")
    }
    async fn delete(&self, _: &str) -> Result<(), Failure> {
        unreachable!()
    }
}
async fn serve(router: Router) -> Url {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}", socket.local_addr().unwrap())).unwrap();
    tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    url
}
// A valid 1x1 GIF with deterministic comment blocks, generated in memory.
fn gif(seed: u8) -> Vec<u8> {
    let mut data = STANDARD
        .decode("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==")
        .unwrap();
    assert_eq!(data.pop(), Some(59));
    data.extend([33, 254]);
    for _ in 0..64 {
        data.push(255);
        data.extend([seed; 255]);
    }
    data.extend([0, 59]);
    data
}
fn payload(path: &str) -> String {
    let parts:Vec<_>=[1,2,1].into_iter().map(|n|{
 let b=STANDARD.encode(gif(n));let url=format!("data:image/gif;base64,{b}");
 match path{
 "/v1/messages"=>json!({"type":"image","source":{"type":"base64","media_type":"image/gif","data":b}}),
 "/v1/responses"=>json!({"type":"input_image","image_url":url}),
 _=>json!({"type":"image_url","image_url":{"url":url}})
 }}).collect();
    let field = if path == "/v1/responses" {
        "input"
    } else {
        "messages"
    };
    json!({(field):[{"role":"user","content":parts}],"model":"fixture","stream":true}).to_string()
}

#[tokio::test]
async fn compare_paths() {
    let profile:Profile=serde_json::from_value(json!({"kind":"aws-s3","name":"probe","region":"us-east-1","bucket":"photos","prefix":"img/","enabled":true,"signedUrlTtlMinutes":60,"onFailure":"stop"})).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let up = serve(Router::new().fallback(
        move |method: axum::http::Method, uri: Uri, body: Bytes| {
            assert_eq!(method, axum::http::Method::POST);
            let count = std::str::from_utf8(&body)
                .unwrap()
                .matches("https://fixture.invalid/")
                .count();
            log.lock()
                .unwrap()
                .push((uri.path().to_string(), body.len(), count));
            async { ([("content-type", "text/event-stream")], "data: ok\n\n") }
        },
    ))
    .await;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();
    let live = Live::default();
    let router = || {
        proxy::router(1024 * 1024)
            .unwrap()
            .layer(Extension(up.clone()))
            .layer(Extension(live.clone()))
    };
    let ports = [serve(router()).await, serve(router()).await];
    assert_ne!(ports[0], ports[1]);
    for path in ["/v1/chat/completions", "/v1/responses", "/v1/messages"] {
        let body = payload(path);
        let mut times = [vec![], vec![], vec![]];
        let mut sizes = [0; 3];
        for i in 0..20 {
            let dir = tempfile::tempdir().unwrap();
            let store = Storage::default();
            let cache = Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
                .await
                .unwrap();
            live.pipeline.send_replace(Some(
                Pipeline::new(
                    &profile,
                    "mock",
                    Arc::new(cache),
                    1024 * 1024,
                    store.clone(),
                )
                .unwrap(),
            ));
            for (mode, url) in [&up, &ports[i % 2], &ports[1 - i % 2]]
                .into_iter()
                .enumerate()
            {
                let request = client
                    .post(url.join(path).unwrap())
                    .header("content-type", "application/json")
                    .body(body.clone());
                let start = Instant::now();
                let mut res = request.send().await.unwrap();
                assert_eq!(res.status(), 200);
                assert_eq!(res.headers()["content-type"], "text/event-stream");
                let mut event = vec![];
                while !event.ends_with(b"\n\n") {
                    event.extend_from_slice(&res.chunk().await.unwrap().unwrap());
                }
                times[mode].push(start.elapsed().as_micros());
                assert_eq!(event, b"data: ok\n\n");
                let mut rows = seen.lock().unwrap();
                assert_eq!(rows.len(), 1);
                let (actual, size, count) = rows.pop().unwrap();
                assert_eq!(actual, path);
                assert_eq!(count, if mode == 0 { 0 } else { 3 });
                if i > 0 {
                    assert_eq!(sizes[mode], size)
                }
                sizes[mode] = size;
                assert_eq!(
                    *store.0.lock().unwrap(),
                    if mode == 0 {
                        (0, 0)
                    } else {
                        (2, 2 * gif(1).len())
                    }
                );
            }
        }
        assert_eq!(sizes[0], body.len());
        assert_eq!(sizes[1], sizes[2]);
        for (j, t) in times.iter_mut().enumerate() {
            t.sort_unstable();
            println!(
                "{path} {j} bytes={} median={}us p95={}us PUT_bytes={}",
                sizes[j],
                (t[9] + t[10]) / 2,
                t[18],
                if j == 1 { 2 * gif(1).len() } else { 0 }
            );
        }
    }
}
