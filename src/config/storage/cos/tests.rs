use super::*;
use axum::{
    body::Bytes,
    http::{HeaderMap, Uri},
    Router,
};
use std::sync::{Arc, Mutex};

const HOST: &str = "photos-1234567890.cos.ap-guangzhou.myqcloud.com";
fn fixture() -> Cos {
    let mut p:Profile=serde_json::from_value(serde_json::json!({"kind":"tencent-cos","name":"fixture","region":"ap-guangzhou","bucket":"photos","prefix":"img/","enabled":false,"signedUrlTtlMinutes":10,"onFailure":"stop"})).unwrap();
    let creds = br#"{"secret_id":"fixture","secret_key":"synthetic"}"#;
    for invalid in ["photos", "photos-abc", "photos-", "photos.abc-123"] {
        p.bucket = invalid.into();
        assert!(Cos::new(&p, creds).is_err());
    }
    p.bucket = "photos-1234567890".into();
    Cos::new(&p, creds).unwrap()
}
#[test]
fn fixed_signature() {
    let cos = fixture();
    let url = cos
        .signed(&Method::GET, "img/a.png", 1700000000, 1700000600)
        .unwrap();
    assert_eq!(url.authority(), HOST);
    let fields = url
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(fields["q-sign-time"], "1700000000;1700000600");
    // Reference calculated independently with Python hmac and hashlib.
    assert_eq!(
        fields["q-signature"],
        "ccb972ea7caeb5197c6cd4530ff0f188a569474a"
    );
    assert!(cos.signed(&Method::DELETE, "img/../other", 1, 2).is_err());
}
#[tokio::test]
async fn round_trip() {
    let mut cos = fixture();
    let key = "img/a.png";
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/storage_vectors.json")).unwrap();

    for method in [Method::PUT, Method::HEAD, Method::GET, Method::DELETE] {
        let url = cos.signed(&method, key, 1700000000, 1700000600).unwrap();
        let actual = url
            .query_pairs()
            .find(|(k, _)| k == "q-signature")
            .unwrap()
            .1;
        assert!(
            vectors["cos"][method.as_str()] == actual.as_ref(),
            "signature mismatch: {method}"
        );
    }
    assert!(cos.sign(key, std::time::UNIX_EPOCH).is_err());
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    cos.mock = Some(Url::parse(&format!("http://{}", socket.local_addr().unwrap())).unwrap());
    let state = Arc::new(Mutex::new((Vec::new(), Bytes::new())));
    let log = state.clone();
    let app = Router::new().fallback(move |method: Method, h: HeaderMap, u: Uri, b: Bytes| {
        let log = log.clone();
        async move {
            assert_eq!(h["host"], HOST);
            assert_eq!(u.path(), "/img/a.png");
            assert!(!h.contains_key("authorization"));
            let url = Url::parse(&format!("https://{HOST}{u}")).unwrap();
            let fields = url
                .query_pairs()
                .collect::<std::collections::HashMap<_, _>>();
            assert_eq!(fields["q-ak"], "fixture");
            assert_eq!(fields["q-header-list"], "host");
            assert_eq!(fields["q-signature"].len(), 40);
            let mut data = log.lock().unwrap();
            data.0.push(method.clone());
            match method {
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
    cos.upload(key, bytes, "image/png").await.unwrap();
    let url = cos
        .sign(key, SystemTime::now() + Duration::from_secs(600))
        .unwrap();
    assert_eq!(
        cos.head(key).await.unwrap().unwrap().size,
        Some(bytes.len())
    );
    cos.verify(url, bytes).await.unwrap();
    cos.delete(key).await.unwrap();
    task.abort();
    let data = state.lock().unwrap();
    assert_eq!(
        data.0,
        [Method::PUT, Method::HEAD, Method::GET, Method::DELETE]
    );
    assert!(data.1.is_empty());
}
