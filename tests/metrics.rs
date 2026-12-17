use ai_image_bridge::{
    cache::Cache,
    config::{
        storage::{Failure, Objects},
        Conversion, ListenerConfig, Profile,
    },
    proxy::{self, Live, Pipeline},
};
use axum::{Extension, Router};
use reqwest::Url;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::SystemTime,
};

struct Sink(Arc<AtomicUsize>);
impl Objects for Sink {
    async fn upload(&self, _: &str, data: &[u8], _: &str) -> Result<(), Failure> {
        self.0.fetch_add(data.len(), SeqCst);
        Ok(())
    }
    fn sign(&self, key: &str, _: SystemTime) -> Result<Url, Failure> {
        Ok(Url::parse(&format!("https://mock.invalid/{key}?token=private-marker")).unwrap())
    }
    async fn verify(&self, _: Url, _: &[u8]) -> Result<(), Failure> {
        unreachable!()
    }
    async fn delete(&self, _: &str) -> Result<(), Failure> {
        unreachable!()
    }
}
async fn serve(router: Router) -> Url {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!(
        "http://{}/v1/responses",
        socket.local_addr().unwrap()
    ))
    .unwrap();
    tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    url
}
#[tokio::test]
async fn shared_upload_balances_across_ports() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(
        Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
            .await
            .unwrap(),
    );
    let storage = Arc::new(AtomicUsize::new(0));
    let captured = Arc::new(AtomicUsize::new(0));
    let log = captured.clone();
    let up = serve(Router::new().fallback(move |body: String| {
        log.fetch_add(body.len(), SeqCst);
        async move { body }
    }))
    .await;
    let p:Profile=serde_json::from_value(serde_json::json!({"name":"test","kind":"aws-s3","region":"us-east-1","bucket":"photos","prefix":"img/","enabled":true,"signedUrlTtlMinutes":60,"onFailure":"stop"})).unwrap();
    let live = Live::default();
    live.pipeline.send_replace(Some(
        Pipeline::new(&p, "account", cache, 4096, Sink(storage.clone())).unwrap(),
    ));
    let mut urls = vec![];
    for (id, conversion) in [
        ("a", Conversion::On),
        ("b", Conversion::On),
        ("raw", Conversion::Off),
        ("a", Conversion::On),
    ] {
        let rule = ListenerConfig {
            id: id.into(),
            conversion,
            ..Default::default()
        };
        urls.push(
            serve(
                proxy::router(4096)
                    .unwrap()
                    .layer(Extension(live.clone()))
                    .layer(Extension(up.clone()))
                    .layer(Extension(rule)),
            )
            .await,
        );
    }
    let c = reqwest::Client::builder().no_proxy().build().unwrap();
    let raw = r#"{"input":[{"content":[{"type":"input_image","image_url":"data:image/gif;base64,R0lGODlh"}]}]}"#;
    let send = |i: usize, body: &'static str| {
        c.post(urls[i].clone())
            .header("content-type", "application/json")
            .header("authorization", "private-marker")
            .body(body)
            .send()
    };
    let (a, b) = tokio::join!(send(0, raw), send(1, raw));
    assert_eq!(a.unwrap().status(), 200);
    assert_eq!(b.unwrap().status(), 200);
    assert_eq!(send(2, raw).await.unwrap().text().await.unwrap(), raw);
    assert_eq!(send(3, raw).await.unwrap().status(), 200);
    assert_eq!(send(3, "{").await.unwrap().status(), 400);
    let totals = live.metrics.lock().unwrap();
    assert_eq!(totals.rules.len(), 3);
    assert_eq!((totals.requests, totals.errors, totals.error), (5, 1, 400));
    assert_eq!(
        (totals.puts, totals.uploads, totals.uploaded_bytes),
        (1, 1, 6)
    );
    assert_eq!(totals.uploaded_bytes, storage.load(SeqCst) as u64);
    assert_eq!((totals.hits, totals.lookups), (2, 3));
    assert_eq!(totals.rules["raw"].lookups, 0);
    assert_eq!(totals.rules["a"].requests, 3);
    assert_eq!(totals.original, 4 * raw.len() as u64 + 1);
    assert_eq!(totals.forwarded, captured.load(SeqCst) as u64);
    assert!(totals.forwarded > totals.original);
    let v = serde_json::to_value(&*totals).unwrap();
    assert!(!v.to_string().contains("private-marker"));
    for key in [
        "requests",
        "errors",
        "puts",
        "uploads",
        "uploaded_bytes",
        "hits",
        "lookups",
        "original",
        "forwarded",
    ] {
        assert_eq!(
            v[key].as_u64().unwrap(),
            v["rules"]
                .as_object()
                .unwrap()
                .values()
                .map(|r| r[key].as_u64().unwrap())
                .sum::<u64>(),
            "{key}"
        );
    }
}

#[tokio::test]
async fn history_excludes_sensitive_fields() {
    let live = Live::default();
    let upstream = serve(
        Router::new()
            .fallback(|| async { (axum::http::StatusCode::BAD_GATEWAY, "private-marker-error") }),
    )
    .await;
    let rule = ListenerConfig {
        port: 17890,
        name: "private-marker-name".into(),
        id: "stable".into(),
        ..Default::default()
    };
    let mut url = serve(
        proxy::router(4096)
            .unwrap()
            .layer(Extension(live.clone()))
            .layer(Extension(upstream))
            .layer(Extension(rule)),
    )
    .await;
    url.set_query(Some("key=private-marker-query"));
    let body = r#"{"input":"private-marker-prompt"}"#;
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(url)
        .header("authorization", "private-marker-auth")
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 502);
    let records = live.history.list(Some(17890));
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].status, 502);
    assert_eq!(records[0].protocol, "Responses");
    assert_eq!(records[0].input, body.len() as u64);
    let output = serde_json::to_string(&records).unwrap();
    assert!(!output.contains("private-marker"));
    assert!(!output.contains("http"));
    assert!(live.history.list(Some(17891)).is_empty());
    live.history.clear();
    assert!(live.history.list(None).is_empty());
}
