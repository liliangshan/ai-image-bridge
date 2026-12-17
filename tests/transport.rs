use ai_image_bridge::proxy;
use axum::{
    body::Body,
    http::{HeaderMap, StatusCode, Uri},
    response::Response,
    routing::post,
    Extension, Router,
};
use std::{sync::Arc, time::Duration};
use tokio::sync::Notify;

async fn serve(app: Router) -> String {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    url
}
async fn bridge(base: String) -> String {
    serve(
        proxy::router(1024)
            .unwrap()
            .layer(Extension(reqwest::Url::parse(&base).unwrap())),
    )
    .await
}
fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap()
}
#[tokio::test]
async fn two_ports() {
    let c = client();
    let mut ports = vec![];
    for tag in ["first", "second"] {
        let upstream = serve(Router::new().fallback(post(
            move |uri: Uri, h: HeaderMap, body: String| async move {
                assert_eq!(h["authorization"], tag);
                assert!(!h.contains_key("x-remove"));
                assert_eq!(body, "{  }");
                format!("{tag}:{uri}")
            },
        )))
        .await;
        ports.push((tag, bridge(format!("{upstream}/team/v1/?key=fixed")).await));
    }
    for (tag, port) in ports {
        for route in ["chat/completions", "messages", "responses"] {
            let response = c
                .post(format!("{port}/v1/{route}?key=override&a=1&a=2"))
                .header("authorization", tag)
                .header("connection", "x-remove")
                .header("x-remove", "no")
                .header("content-type", "application/json")
                .body("{  }")
                .send()
                .await
                .unwrap();
            assert_eq!(
                response.text().await.unwrap(),
                format!("{tag}:/team/v1/{route}?key=fixed&a=1&a=2")
            );
        }
        let url = format!("{port}/v1/messages");
        for (request, code) in [
            (c.get(&url), 405),
            (c.post(format!("{port}/unknown")), 404),
            (c.post(&url).body("{"), 400),
            (c.post(&url).body("x".repeat(1025)), 413),
            (c.post(&url).header("content-encoding", "gzip"), 415),
        ] {
            assert_eq!(
                request
                    .header("content-type", "application/json")
                    .send()
                    .await
                    .unwrap()
                    .status(),
                code
            );
        }
    }
}

struct Dropped(Arc<Notify>);
impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.notify_one()
    }
}
#[tokio::test]
async fn upstream_semantics() {
    use futures_util::{stream, StreamExt};
    let done = Arc::new(Notify::new());
    let signal = done.clone();
    let upstream = serve(Router::new().route(
        "/v1/messages",
        post(move |body: String| {
            let guard = Dropped(signal.clone());
            async move {
                match body.as_str() {
                    "{}" => Response::builder()
                        .status(StatusCode::TOO_MANY_REQUESTS)
                        .header("retry-after", "3")
                        .body(Body::from("raw error"))
                        .unwrap(),
                    "{ }" => Response::builder()
                        .status(307)
                        .header("location", "/never")
                        .body(Body::empty())
                        .unwrap(),
                    _ => {
                        let first = stream::once(async {
                            Ok::<_, std::convert::Infallible>("data: first\n\n")
                        });
                        let wait = stream::once(async move {
                            let _guard = guard;
                            std::future::pending().await
                        });
                        Response::builder()
                            .header("content-type", "text/event-stream")
                            .body(Body::from_stream(first.chain(wait)))
                            .unwrap()
                    }
                }
            }
        }),
    ))
    .await;
    let url = format!(
        "{}/v1/messages",
        bridge(format!("{upstream}/v1/messages/")).await
    );
    let c = client();
    let post = |body: &'static str| {
        c.post(&url)
            .header("content-type", "application/json")
            .body(body)
            .send()
    };
    let error = post("{}").await.unwrap();
    assert_eq!(error.status(), 429);
    assert_eq!(error.headers()["retry-after"], "3");
    assert_eq!(error.text().await.unwrap(), "raw error");
    assert_eq!(post("{ }").await.unwrap().status(), 307);
    done.notified().await;
    let mut stream = post("{\"stream\":true}").await.unwrap();
    assert_eq!(stream.chunk().await.unwrap().unwrap(), "data: first\n\n");
    drop(stream);
    tokio::time::timeout(Duration::from_secs(2), done.notified())
        .await
        .unwrap();
}

#[tokio::test]
async fn sse_backpressure() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let polls = Arc::new(AtomicUsize::new(0));
    let count = polls.clone();
    let upstream = serve(Router::new().fallback(move || {
        let n = count.clone();
        async move {
            let chunk = axum::body::Bytes::from(format!("data: {}\n\n", "x".repeat(65536)));
            let stream = futures_util::stream::iter((0..2048).map(move |_| {
                n.fetch_add(1, SeqCst);
                Ok::<_, std::convert::Infallible>(chunk.clone())
            }));
            Response::builder()
                .header("content-type", "text/event-stream")
                .body(Body::from_stream(stream))
                .unwrap()
        }
    }))
    .await;
    let base = bridge(upstream).await;
    let mut res = client()
        .post(format!("{base}/v1/messages"))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let paused = polls.load(SeqCst);
    assert!((1..2048).contains(&paused));
    tokio::time::timeout(Duration::from_secs(2), async {
        while polls.load(SeqCst) == paused {
            assert!(res.chunk().await.unwrap().is_some());
        }
    })
    .await
    .unwrap();
}
