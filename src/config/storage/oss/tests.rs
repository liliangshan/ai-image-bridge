use super::*;
use axum::{
    body::Bytes,
    http::{HeaderMap, Uri},
    Router,
};
use std::sync::{Arc, Mutex};

const HOST: &str = "photos.oss-cn-hangzhou.aliyuncs.com";
fn fixture() -> Oss {
    let mut p:Profile=serde_json::from_value(serde_json::json!({"kind":"aliyun-oss","name":"fixture","region":"oss-cn-hangzhou","bucket":"photos","prefix":"img/","enabled":false,"signedUrlTtlMinutes":10,"onFailure":"stop"})).unwrap();
    let creds = br#"{"access_key_id":"fixture","access_key_secret":"synthetic"}"#;
    for invalid in ["ab", "photos.bad", "Photos", "-photos", "photos-"] {
        p.bucket = invalid.into();
        assert!(Oss::new(&p, creds).is_err());
    }
    p.bucket = "photos".into();
    for invalid in ["cn-hangzhou", "oss-cn-hangzhou-internal"] {
        p.region = invalid.into();
        assert!(Oss::new(&p, creds).is_err());
    }
    p.region = "oss-cn-hangzhou".into();
    Oss::new(&p, creds).unwrap()
}
#[tokio::test]
async fn round_trip() {
    let mut oss = fixture();
    let key = "img/a.png";
    let vectors: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/storage_vectors.json")).unwrap();
    let now = std::time::UNIX_EPOCH + Duration::from_secs(1700000000);
    for method in [Method::PUT, Method::HEAD, Method::GET, Method::DELETE] {
        let url = oss
            .signed(
                &method,
                key,
                (method == Method::PUT).then_some("image/png"),
                now,
                600,
            )
            .unwrap();
        let actual = url
            .query_pairs()
            .find(|(k, _)| k == "x-oss-signature")
            .unwrap()
            .1;
        assert!(
            vectors["oss"][method.as_str()] == actual.as_ref(),
            "signature mismatch: {method}"
        );
    }
    assert!(oss.sign(key, std::time::UNIX_EPOCH).is_err());
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    oss.mock = Some(Url::parse(&format!("http://{}", socket.local_addr().unwrap())).unwrap());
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
            assert_eq!(fields["x-oss-signature-version"], "OSS4-HMAC-SHA256");
            assert_eq!(fields["x-oss-signature"].len(), 64);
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
    oss.upload(key, bytes, "image/png").await.unwrap();
    let url = oss
        .sign(key, SystemTime::now() + Duration::from_secs(600))
        .unwrap();
    assert_eq!(
        oss.head(key).await.unwrap().unwrap().size,
        Some(bytes.len())
    );
    oss.verify(url, bytes).await.unwrap();
    oss.delete(key).await.unwrap();
    task.abort();
    let data = state.lock().unwrap();
    assert_eq!(
        data.0,
        [Method::PUT, Method::HEAD, Method::GET, Method::DELETE]
    );
    assert!(data.1.is_empty());
}
#[test]
fn sdk_vectors() {
    let oss = fixture();
    let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1767225600);
    // Generated with ali-oss/lib/common/signUtils at 2026-01-01T00:00:00Z.
    for (method, mime, expected) in [
        (
            Method::PUT,
            Some("image/png"),
            "3997458edd27302dd8e602af14e8afb46cc94d1945d621ded2bd404c7b0a18fc",
        ),
        (
            Method::GET,
            None,
            "2ff09676166181cee39f075d1fb8db347bc4f21778b2d01be540f57c3519b992",
        ),
        (
            Method::DELETE,
            None,
            "4be2f7b05eb60ce05843458ef11d1ef8d06e865e36bd397867df5a51f417e7bd",
        ),
    ] {
        let url = oss.signed(&method, "img/a.png", mime, time, 600).unwrap();
        assert_eq!(url.authority(), HOST);
        assert_eq!(url.path(), "/img/a.png");
        assert_eq!(
            url.query_pairs()
                .find(|(k, _)| k == "x-oss-signature")
                .unwrap()
                .1,
            expected
        );
    }
    assert!(oss
        .signed(&Method::DELETE, "img/../other", None, time, 300)
        .is_err());
}
