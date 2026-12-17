use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::UNIX_EPOCH;

const BATCH: &[u8] = br#"{"input":[{"content":[{"type":"input_image","image_url":"data:image/gif;base64,R0lGODlh"},{"type":"input_image","image_url":"data:image/gif;base64,R0lGODlhAQ=="}]}]}"#;

#[tokio::test(start_paused = true)]
async fn slow_batch_refresh_and_deadline() {
    for mode in ["renew", "stale", "timeout"] {
        for inline in [false, true] {
            let calls = Arc::new(AtomicUsize::new(0));
            let count = calls.clone();
            let time = Arc::new(AtomicUsize::new(0));
            let now = time.clone();
            let pipeline = Pipeline {
                concurrency: 1,
                max: 1024,
                inline,
                manual: None,
                cleanup: None,
                recover: Arc::new(|| Box::pin(async { Ok(0) })),
                clock: Arc::new(move || UNIX_EPOCH + Duration::from_secs(now.load(SeqCst) as u64)),
                resolve: Arc::new(move |_| {
                    let i = count.fetch_add(1, SeqCst);
                    if i == 1 {
                        time.store(350, SeqCst);
                    }
                    Box::pin(async move {
                        if i >= 2 && mode == "timeout" {
                            std::future::pending::<()>().await;
                        }
                        let expires = if i == 0 || (i >= 2 && mode == "stale") {
                            600
                        } else {
                            950
                        };
                        Ok((
                            format!("https://mock.invalid/{i}"),
                            i < 2,
                            UNIX_EPOCH + Duration::from_secs(expires),
                        ))
                    })
                }),
            };
            let metrics = super::super::Metrics::default();
            let start = tokio::time::Instant::now();
            let result = pipeline
                .prepare("/v1/responses", Bytes::from_static(BATCH), &metrics)
                .await;
            assert_eq!(metrics.lock().unwrap().lookups, 2);
            assert_eq!(calls.load(SeqCst), if mode == "stale" { 4 } else { 3 });
            if mode == "renew" {
                let output = String::from_utf8(result.unwrap().to_vec()).unwrap();
                assert!(
                    output.contains("mock.invalid/2")
                        && output.contains("mock.invalid/1")
                        && !output.contains("mock.invalid/0")
                );
            } else if inline {
                assert_eq!(result.unwrap().as_ref(), BATCH)
            } else {
                assert_eq!(result, Err(StatusCode::BAD_GATEWAY))
            }
            if mode == "timeout" {
                assert_eq!(start.elapsed(), Duration::from_secs(30));
            }
        }
    }
}
