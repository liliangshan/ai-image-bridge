#[path = "support/pipeline.rs"]
mod pipeline;
mod support;

#[test]
fn image_replacements_are_scoped() {
    use ai_image_bridge::images::Plan;
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    let url = "https://objects.invalid/p.png";
    for (route, mut input) in samples() {
        let mut paths = vec![];
        match route {
            "/v1/messages" => {
                let block = input["messages"][0]["content"][0].clone();
                input["messages"][0]["content"] = json!([block,{"type":"tool_result","tool_use_id":"keep","content":[block,{"type":"document","source":block["source"]}]}]);
                paths.extend([
                    "/messages/0/content/0/source",
                    "/messages/0/content/1/content/0/source",
                ]);
            }
            "/v1/responses" => {
                let block = input["input"][0]["content"][0].clone();
                input["input"].as_array_mut().unwrap().push(json!({"type":"function_call_output","call_id":"keep","output":[block,{"type":"input_image","file_id":"keep"}]}));
                paths.extend([
                    "/input/0/content/0/image_url",
                    "/input/1/output/0/image_url",
                ]);
            }
            _ => paths.push("/messages/0/content/0/image_url/url"),
        }
        input["unknown"] = json!({"text":"data:image/png;base64,invalid","id":9});
        let raw = serde_json::to_vec_pretty(&input).unwrap();
        let plan = Plan::scan(route, &raw, 1024).unwrap();
        assert_eq!(plan.images().len(), 1);
        let (&key, image) = plan.images().first_key_value().unwrap();
        assert_eq!(key[..], Sha256::digest(&image.bytes)[..]);
        assert_eq!(image.mime, "image/png");
        let out = plan.replace(&[(key, url.to_owned())].into()).unwrap();
        for path in paths {
            *input.pointer_mut(path).unwrap() = if path.ends_with("/source") {
                json!({"type":"url","url":url})
            } else {
                json!(url)
            };
        }
        assert_eq!(serde_json::from_slice::<Value>(&out).unwrap(), input);
        let unchanged = serde_json::to_vec_pretty(&input).unwrap();
        assert_eq!(
            Plan::scan(route, &unchanged, 1024)
                .unwrap()
                .replace(&Default::default())
                .unwrap(),
            unchanged
        );
    }
}

#[test]
fn reject_entire_batch_before_storage() {
    use ai_image_bridge::images::{Error, Plan};
    use serde_json::json;
    let storage = FakeStorage::default();
    for (bad, expected) in [
        ("data:image/png;base64,!!!!", Error::Invalid),
        ("data:image/png;base64,R0lGODlh", Error::Invalid),
        ("data:image/svg+xml;base64,R0lGODlh", Error::Invalid),
        ("data:image/gif;base64,R0lGODlhAA==", Error::TooLarge),
    ] {
        let raw=serde_json::to_vec(&json!({"input":[{"content":[{"type":"input_image","image_url":"data:image/gif;base64,R0lGODlh"},{"type":"input_image","image_url":bad}]}]})).unwrap();
        let result = Plan::scan("/v1/responses", &raw, 6).map(|plan| {
            for image in plan.images().values() {
                storage.upload(&image.bytes, &image.mime).unwrap();
            }
        });
        assert_eq!(result, Err(expected));
    }
    assert!(storage.uploads.lock().unwrap().is_empty());
}

#[tokio::test]
async fn replay_samples_through_proxy() {
    let c = client();
    let mut servers = Vec::new();
    for token in ["alpha", "beta"] {
        let upstream = Upstream::start(Reply::Echo).await;
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let target = reqwest::Url::parse(&upstream.url).unwrap();
        let app = ai_image_bridge::proxy::router(4096)
            .unwrap()
            .layer(axum::Extension(target));
        tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        servers.push((addr, token, upstream));
    }
    for (addr, token, upstream) in servers {
        for (path, sample) in samples() {
            let bytes = serde_json::to_vec_pretty(&sample).unwrap();
            let result = c
                .post(format!("http://{addr}{path}"))
                .header("content-type", "application/json")
                .header("x-api-key", token)
                .body(bytes.clone())
                .send()
                .await
                .unwrap();
            assert_eq!(result.bytes().await.unwrap(), bytes);
            let calls = upstream.calls.lock().unwrap();
            let last = calls.last().unwrap();
            assert_eq!(last.uri.path(), path);
            assert_eq!(last.headers["x-api-key"], token);
            assert_eq!(last.body, bytes);
        }
        assert_eq!(upstream.calls.lock().unwrap().len(), 3);
    }
}

#[tokio::test]
async fn listener_lifecycle() {
    use ai_image_bridge::{
        config::ListenerConfig,
        listeners::{validate, RuleError::*},
        Bridge,
    };
    use axum::{routing::post, Extension, Router};
    let rule = |port, host: &str| ListenerConfig {
        name: host.into(),
        port,
        base_url: format!("https://{host}"),
        ..Default::default()
    };
    let a = Upstream::start(Reply::Echo).await;
    let b = Upstream::start(Reply::Echo).await;
    let (left, right) = (a.url.clone(), b.url.clone());
    let router = Router::new().fallback(post(
        move |Extension(target): Extension<tauri::Url>, body: String| {
            let dest = match target.host_str().unwrap() {
                "a.invalid" => left.clone(),
                "b.invalid" => right.clone(),
                _ => panic!(),
            };
            async move {
                client()
                    .post(dest)
                    .body(body)
                    .send()
                    .await
                    .unwrap()
                    .text()
                    .await
                    .unwrap()
            }
        },
    ));
    let mut bridge = Bridge::default();
    let sockets = [
        std::net::TcpListener::bind("127.0.0.1:0").unwrap(),
        std::net::TcpListener::bind("127.0.0.1:0").unwrap(),
    ];
    let mut ports = sockets.each_ref().map(|s| s.local_addr().unwrap().port());
    ports.sort_unstable();
    let [first_port, second_port] = ports;
    drop(sockets);
    let first = rule(first_port, "a.invalid");
    let second = rule(second_port, "b.invalid");
    bridge.start(&first, router.clone()).await.unwrap();
    bridge.start(&second, router.clone()).await.unwrap();
    assert_eq!(bridge.start(&first, router.clone()).await, Err(Duplicate));
    assert_eq!(
        bridge.edit(first_port, &second, router.clone()).await,
        Err(Duplicate)
    );
    let occupied = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let busy = rule(occupied.local_addr().unwrap().port(), "b.invalid");
    assert_eq!(
        bridge.edit(first_port, &busy, router.clone()).await,
        Err(Occupied)
    );
    assert_eq!(validate(&rule(0, "a.invalid")), Err(InvalidPort));
    assert!(serde_json::from_str::<ListenerConfig>(
        r#"{"name":"x","port":65536,"base_url":"https://a.invalid"}"#
    )
    .is_err());
    for host in [
        "localhost.:80",
        "127.1:81",
        "[::1]",
        "[::ffff:127.0.0.1]",
        "0.0.0.0",
    ] {
        assert_eq!(
            bridge
                .edit(first_port, &rule(first_port, host), router.clone())
                .await,
            Err(SelfRoute)
        );
    }
    assert_eq!(
        validate(&rule(first_port, "user:secret@a.invalid")),
        Err(InvalidUpstream)
    );
    assert_eq!(bridge.active_ports(), [first_port, second_port]);
    let c = client();
    for (port, msg) in [(first_port, "one"), (second_port, "two")] {
        assert_eq!(
            c.post(format!("http://127.0.0.1:{port}/"))
                .body(msg)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
            msg
        );
    }
    assert_eq!(a.calls.lock().unwrap()[0].body, "one");
    assert_eq!(b.calls.lock().unwrap()[0].body, "two");
    bridge
        .edit(first_port, &rule(first_port, "b.invalid"), router.clone())
        .await
        .unwrap();
    c.post(format!("http://127.0.0.1:{first_port}/"))
        .body("three")
        .send()
        .await
        .unwrap();
    assert_eq!(b.calls.lock().unwrap()[1].body, "three");
    bridge.stop(first_port).await.unwrap();
    assert_eq!(bridge.active_ports(), [second_port]);
    bridge.start(&first, router).await.unwrap();
    bridge.shutdown().await;
    for port in [first_port, second_port] {
        tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
    }
}
use ai_image_bridge::{Clock, Storage};
use std::time::Duration;
use support::*;
fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

#[tokio::test]
async fn independent_captures() {
    let a = Upstream::start(Reply::Echo).await;
    let b = Upstream::start(Reply::Echo).await;
    assert_ne!(a.url, b.url);
    let c = client();
    for (path, json) in samples() {
        let bytes = serde_json::to_vec_pretty(&json).unwrap();
        for server in [&a, &b] {
            let response = c
                .post(format!("{}{path}", server.url))
                .header("content-type", "application/json")
                .body(bytes.clone())
                .send()
                .await
                .unwrap();
            assert_eq!(response.bytes().await.unwrap(), bytes);
            let log = server.calls.lock().unwrap();
            let entry = log.last().unwrap();
            assert_eq!(entry.uri.path(), path);
            assert_eq!(entry.body, bytes);
            assert_eq!(entry.headers["content-type"], "application/json");
        }
    }
    assert_eq!(a.calls.lock().unwrap().len(), 3);
    assert_eq!(b.calls.lock().unwrap().len(), 3);
}
#[tokio::test]
async fn gated_stream() {
    let s = Upstream::start(Reply::Stream).await;
    let mut response = client().post(&s.url).send().await.unwrap();
    assert_eq!(response.chunk().await.unwrap().unwrap(), "data: first\n\n");
    assert!(
        tokio::time::timeout(Duration::from_millis(20), response.chunk())
            .await
            .is_err()
    );
    s.finish.notify_one();
    assert_eq!(response.text().await.unwrap(), "data: [DONE]\n\n");
}
#[tokio::test]
async fn timeout_without_retry() {
    let s = Upstream::start(Reply::Stall).await;
    assert!(client()
        .post(&s.url)
        .timeout(Duration::from_millis(500))
        .send()
        .await
        .unwrap_err()
        .is_timeout());
    assert_eq!(s.calls.lock().unwrap().len(), 1);
}
#[test]
fn expires_at_deadline() {
    let s = FakeStorage::default();
    let key = s.upload(b"fixture", "image/png").unwrap();
    let ttl = Duration::from_secs(60);
    let link = s.sign(&key, s.clock.now() + ttl).unwrap();
    assert!(s.valid(&link));
    s.clock.advance(ttl);
    assert!(!s.valid(&link));
    assert!(s.valid(&s.sign(&key, s.clock.now() + ttl).unwrap()));
    assert_eq!(s.uploads.lock().unwrap().len(), 1);
}
