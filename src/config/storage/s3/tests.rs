use super::*;
use axum::{
    body::Bytes,
    http::{HeaderMap, Uri},
    Router,
};
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn round_trip() {
    let raw = include_str!("../../../../docs/DEVELOPMENT.md")
        .split("```toml")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let mut p = toml::from_str::<crate::config::Settings>(raw)
        .unwrap()
        .storage
        .unwrap();
    p.endpoint = Some("https://store.invalid:9443".into());
    p.bucket = "photos".into();
    p.region = "us-east-1".into();
    p.prefix = "img/".into();
    for (style, host, path) in [
        ("virtual-hosted", "photos.store.invalid:9443", "/img/a.png"),
        ("path-style", "store.invalid:9443", "/photos/img/a.png"),
        ("aws", "photos.s3.us-east-1.amazonaws.com", "/img/a.png"),
    ] {
        if style == "aws" {
            p.switch_to_aws();
            assert!(p.endpoint.is_none() && p.addressing_style.is_none() && !p.enabled)
        } else {
            p.addressing_style = Some(style.into())
        }
        let mut s = S3::new(&p, br#"{"access_key":"fixture","secret_key":"synthetic"}"#).unwrap();
        let key = "img/a.png";
        let vectors: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tests/storage_vectors.json")).unwrap();
        let now = std::time::UNIX_EPOCH + Duration::from_secs(1700000000);
        for method in [Method::PUT, Method::HEAD, Method::GET, Method::DELETE] {
            let url = s.presign(method.clone(), key, now, 600).unwrap();
            let actual = url
                .query_pairs()
                .find(|(k, _)| k == "X-Amz-Signature")
                .unwrap()
                .1;
            assert!(
                vectors[style][method.as_str()] == actual.as_ref(),
                "signature mismatch: {method}"
            );
        }
        assert!(s.sign(key, std::time::UNIX_EPOCH).is_err());
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        s.mock = Some(Url::parse(&format!("http://{}", socket.local_addr().unwrap())).unwrap());
        let state = Arc::new(Mutex::new((Vec::new(), Bytes::new())));
        let log = state.clone();
        let app = Router::new().fallback(move |m: Method, h: HeaderMap, u: Uri, b: Bytes| {
            let log = log.clone();
            async move {
                assert_eq!(h["host"], host);
                assert_eq!(u.path(), path);
                assert!(!h.contains_key("authorization"));
                let query = u.query().unwrap();
                assert!(query.contains("AWS4-HMAC-SHA256"));
                assert!(query.contains("%2Fus-east-1%2Fs3%2Faws4_request"));
                assert_eq!(query.rsplit_once('=').unwrap().1.len(), 64);
                let mut data = log.lock().unwrap();
                data.0.push(m.clone());
                match m {
                    Method::PUT => {
                        assert_eq!(h["content-type"], "image/png");
                        data.1 = b
                    }
                    Method::HEAD | Method::GET => return data.1.clone(),
                    Method::DELETE => data.1 = Bytes::new(),
                    _ => panic!(),
                };
                Bytes::new()
            }
        });
        let task = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
        let key = "img/a.png";
        let bytes = b"synthetic image";
        s.upload(key, bytes, "image/png").await.unwrap();
        let url = s
            .sign(key, SystemTime::now() + Duration::from_secs(600))
            .unwrap();
        assert_eq!(url.authority(), host);
        assert_eq!(s.head(key).await.unwrap().unwrap().size, Some(bytes.len()));
        s.verify(url, bytes).await.unwrap();
        s.delete(key).await.unwrap();
        task.abort();
        let data = state.lock().unwrap();
        assert_eq!(
            data.0,
            [Method::PUT, Method::HEAD, Method::GET, Method::DELETE]
        );
        assert!(data.1.is_empty());
    }
}
