use super::{client, support::*};
use ai_image_bridge::{
    cache::Cache,
    config::{
        storage::{Failure, Objects},
        Profile,
    },
    proxy::{self, Pipeline},
};
use axum::Extension;
use reqwest::Url;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::SystemTime,
};

#[tokio::test]
async fn cold_warm_and_bypass() {
    for (path, sample) in samples() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Arc::new(
            Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
                .await
                .unwrap(),
        );
        let n = Arc::new(AtomicUsize::new(0));
        let up = Upstream::start(Reply::Echo).await;
        let enabled = serve(&up.url, Some(pipeline(cache, "stop", n.clone()))).await;
        let disabled = serve(&up.url, None).await;
        let raw = serde_json::to_vec_pretty(&sample).unwrap();
        let plain = b"{  \"model\": \"mock\" }\n";
        assert_eq!(
            send(&disabled, path, &raw).await.bytes().await.unwrap(),
            raw
        );
        assert_eq!(
            send(&enabled, path, plain)
                .await
                .bytes()
                .await
                .unwrap()
                .as_ref(),
            plain
        );
        assert_eq!(n.load(SeqCst), 0);
        let first = send(&enabled, path, &raw).await.text().await.unwrap();
        assert!(first.contains("https://objects.invalid/"));
        assert!(!first.contains("base64"));
        assert_eq!(
            send(&enabled, path, &raw).await.text().await.unwrap(),
            first
        );
        assert_eq!(n.load(SeqCst), 1);
        assert_eq!(up.calls.lock().unwrap().len(), 4);
    }
}
#[tokio::test]
async fn partial_failure() {
    use serde_json::json;
    for (path, mut sample) in samples() {
        let (field, second) = match path {
            "/v1/messages" => (
                "messages",
                json!({"type":"image","source":{"type":"base64","media_type":"image/gif","data":"R0lGODlh"}}),
            ),
            "/v1/responses" => (
                "input",
                json!({"type":"input_image","image_url":"data:image/gif;base64,R0lGODlh"}),
            ),
            _ => (
                "messages",
                json!({"type":"image_url","image_url":{"url":"data:image/gif;base64,R0lGODlh"}}),
            ),
        };
        sample[field][0]["content"]
            .as_array_mut()
            .unwrap()
            .push(second);
        let raw = serde_json::to_vec_pretty(&sample).unwrap();
        for policy in ["inline", "stop"] {
            let dir = tempfile::tempdir().unwrap();
            let cache = Arc::new(
                Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
                    .await
                    .unwrap(),
            );
            let n = Arc::new(AtomicUsize::new(0));
            let up = Upstream::start(Reply::Echo).await;
            let base = serve(&up.url, Some(pipeline(cache, policy, n.clone()))).await;
            let response = send(&base, path, &raw).await;
            assert_eq!(n.load(SeqCst), 2);
            let log = up.calls.lock().unwrap();
            if policy == "inline" {
                assert_eq!(response.status(), 200);
                assert_eq!(log.len(), 1);
                assert_eq!(log[0].body, raw);
            } else {
                assert_eq!(response.status(), 502);
                assert!(log.is_empty());
            }
        }
    }
}

#[tokio::test]
async fn upstream_error_is_not_replayed() {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let log = calls.clone();
    let app = axum::Router::new().fallback(move |body: String| {
        log.fetch_add(1, SeqCst);
        async move {
            assert!(body.contains("https://objects.invalid/"));
            (reqwest::StatusCode::SERVICE_UNAVAILABLE, "unavailable")
        }
    });
    let task = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(
        Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
            .await
            .unwrap(),
    );
    let base = serve(
        &url,
        Some(pipeline(cache, "inline", Arc::new(AtomicUsize::new(0)))),
    )
    .await;
    for (index, (path, sample)) in samples().into_iter().enumerate() {
        let response = send(&base, path, &serde_json::to_vec(&sample).unwrap()).await;
        assert_eq!(response.status(), 503);
        assert_eq!(response.text().await.unwrap(), "unavailable");
        assert_eq!(calls.load(SeqCst), index + 1);
    }
    task.abort();
}

#[tokio::test]
async fn release_comparison() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let png = include_bytes!("../../icons/icon.png");
    let raw = serde_json::to_vec(&serde_json::json!({"model":"mock","stream":true,"input":[{"role":"user","content":[{"type":"input_image","image_url":format!("data:image/png;base64,{}",STANDARD.encode(png))}]}]})).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(
        Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
            .await
            .unwrap(),
    );
    let count = Arc::new(AtomicUsize::new(0));
    let up = Upstream::start(Reply::Stream).await;
    let base = serve(&up.url, Some(pipeline(cache, "stop", count.clone()))).await;
    let c = client();
    for (mode, host) in [("direct", &up.url), ("cold", &base), ("warm", &base)] {
        let before = count.load(SeqCst);
        let request = c
            .post(format!("{host}/v1/responses"))
            .header("content-type", "application/json")
            .body(raw.clone());
        let start = std::time::Instant::now();
        let mut res = request.send().await.unwrap();
        assert_eq!(res.chunk().await.unwrap().unwrap(), "data: first\n\n");
        let micros = start.elapsed().as_micros();
        let bytes = up.calls.lock().unwrap().last().unwrap().body.len();
        let uploads = count.load(SeqCst) - before;
        assert_eq!(uploads, usize::from(mode == "cold"));
        assert_eq!(bytes == raw.len(), mode == "direct");
        println!(
            "{mode}: request={bytes} storage={} first_event_us={micros}",
            uploads * png.len()
        );
        up.finish.notify_one();
        assert_eq!(res.text().await.unwrap(), "data: [DONE]\n\n");
    }
}

struct Store(Arc<AtomicUsize>);
impl Objects for Store {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> Result<(), Failure> {
        if self.0.fetch_add(1, SeqCst) == 1 {
            Err(Failure::Transport)
        } else {
            Ok(())
        }
    }
    fn sign(&self, key: &str, _: SystemTime) -> Result<Url, Failure> {
        Ok(Url::parse(&format!("https://objects.invalid/{key}")).unwrap())
    }
    async fn verify(&self, _: Url, _: &[u8]) -> Result<(), Failure> {
        panic!("unexpected revalidation")
    }
    async fn delete(&self, _: &str) -> Result<(), Failure> {
        unreachable!()
    }
}

async fn serve(upstream: &str, pipeline: Option<Pipeline>) -> String {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    let mut app = proxy::router(16384)
        .unwrap()
        .layer(Extension(Url::parse(upstream).unwrap()));
    if let Some(p) = pipeline {
        app = app.layer(Extension(p));
    }
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    format!("http://{address}")
}
fn pipeline(cache: Arc<Cache>, policy: &str, count: Arc<AtomicUsize>) -> Pipeline {
    let p:Profile=serde_json::from_value(serde_json::json!({"name":"mock","kind":"aws-s3","region":"us-east-1","bucket":"photos","prefix":"img/","enabled":true,"signedUrlTtlMinutes":60,"onFailure":policy})).unwrap();
    Pipeline::new(&p, "test", cache, 4096, Store(count)).unwrap()
}
async fn send(base: &str, path: &str, raw: &[u8]) -> reqwest::Response {
    client()
        .post(format!("{base}{path}"))
        .header("content-type", "application/json")
        .body(raw.to_vec())
        .send()
        .await
        .unwrap()
}
