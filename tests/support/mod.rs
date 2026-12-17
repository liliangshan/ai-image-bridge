use ai_image_bridge::{Clock, Storage};
use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, Uri},
    response::{IntoResponse, Response},
    routing::post,
    Router,
};
use futures_util::{stream, StreamExt};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use tokio::sync::Notify;

pub struct Capture {
    pub uri: Uri,
    pub headers: HeaderMap,
    pub body: Bytes,
}
#[derive(Clone, Copy)]
pub enum Reply {
    Echo,
    Stream,
    Stall,
}
pub struct Upstream {
    pub url: String,
    pub calls: Arc<Mutex<Vec<Capture>>>,
    pub finish: Arc<Notify>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Upstream {
    fn drop(&mut self) {
        self.task.abort()
    }
}
impl Upstream {
    pub async fn start(reply: Reply) -> Self {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", socket.local_addr().unwrap());
        let calls = Arc::new(Mutex::new(Vec::new()));
        let finish = Arc::new(Notify::new());
        let log = calls.clone();
        let gate = finish.clone();
        let app = Router::new()
            .fallback(post(move |uri: Uri, headers: HeaderMap, body: Bytes| {
                let gate = gate.clone();
                log.lock().unwrap().push(Capture {
                    uri,
                    headers,
                    body: body.clone(),
                });
                async move {
                    match reply {
                        Reply::Echo => body.into_response(),
                        Reply::Stall => std::future::pending::<Response>().await,
                        Reply::Stream => {
                            let first = stream::once(async {
                                Ok::<_, std::convert::Infallible>("data: first\n\n")
                            });
                            let last = stream::once(async move {
                                gate.notified().await;
                                Ok("data: [DONE]\n\n")
                            });
                            Response::builder()
                                .header("content-type", "text/event-stream")
                                .body(Body::from_stream(first.chain(last)))
                                .unwrap()
                        }
                    }
                }
            }))
            .layer(axum::extract::DefaultBodyLimit::disable());
        let task = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        Self {
            url,
            calls,
            finish,
            task,
        }
    }
}

#[derive(Clone, Default)]
pub struct FakeClock(Arc<Mutex<Duration>>);
impl Clock for FakeClock {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + *self.0.lock().unwrap()
    }
}
impl FakeClock {
    pub fn advance(&self, by: Duration) {
        *self.0.lock().unwrap() += by
    }
}
#[derive(Default)]
pub struct FakeStorage {
    pub clock: FakeClock,
    pub uploads: Mutex<Vec<(Vec<u8>, String)>>,
    links: Mutex<std::collections::HashMap<String, SystemTime>>,
}
impl Storage for FakeStorage {
    type Error = ();
    fn upload(&self, image: &[u8], mime: &str) -> Result<String, ()> {
        let mut log = self.uploads.lock().unwrap();
        log.push((image.to_vec(), mime.into()));
        Ok(log.len().to_string())
    }
    fn sign(&self, key: &str, expiry: SystemTime) -> Result<String, ()> {
        let mut links = self.links.lock().unwrap();
        let url = format!("https://objects.invalid/{key}?ticket={}", links.len());
        links.insert(url.clone(), expiry);
        Ok(url)
    }
}
impl FakeStorage {
    pub fn valid(&self, url: &str) -> bool {
        self.links
            .lock()
            .unwrap()
            .get(url)
            .is_some_and(|expiry| self.clock.now() < *expiry)
    }
}

pub fn samples() -> [(&'static str, serde_json::Value); 3] {
    use serde_json::json;
    let png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    let uri = format!("data:image/png;base64,{png}");
    [
        (
            "/v1/chat/completions",
            json!({"model":"mock","messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":uri,"detail":"low"}}]}]}),
        ),
        (
            "/v1/responses",
            json!({"model":"mock","input":[{"role":"user","content":[{"type":"input_image","image_url":uri}]}]}),
        ),
        (
            "/v1/messages",
            json!({"model":"mock","max_tokens":32,"messages":[{"role":"user","content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":png}}]}]}),
        ),
    ]
}
