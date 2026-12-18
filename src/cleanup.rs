//! One worker follows the currently authorized pipeline across all listeners.
use ai_image_bridge::proxy::Live;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Default, serde::Serialize)]
pub struct Status {
    last: u64,
    next: u64,
    removed: usize,
    failed: bool,
}
impl Status {
    pub fn record(&mut self, result: &ai_image_bridge::cache::Impact) {
        self.last = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.failed = result.failed > 0;
        self.removed = result.removed;
    }
}
pub type Report = Arc<Mutex<Status>>;
#[tauri::command]
pub fn cleanup_status(cloud: tauri::State<'_, crate::desktop::Cloud>) -> Status {
    cloud.report.lock().unwrap().clone()
}

pub async fn schedule(live: Live, report: Report) {
    let mut changes = live.pipeline.subscribe();
    let mut retry = 60;
    loop {
        let guard = live.transition.read().await;
        let task = changes
            .borrow_and_update()
            .as_ref()
            .and_then(|p| p.cleanup.clone());
        let Some(run) = task else {
            drop(guard);
            *report.lock().unwrap() = Status::default();
            if changes.changed().await.is_err() {
                break;
            }
            retry = 60;
            continue;
        };
        let result = run().await;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let delay = if result.is_err() {
            let delay = retry;
            retry = (retry * 2).min(3600);
            delay
        } else {
            retry = 60;
            3600
        };
        *report.lock().unwrap() = Status {
            last: now,
            next: now + delay,
            failed: result.is_err(),
            removed: result.unwrap_or_default(),
        };
        drop(guard);
        tokio::select! {changed=changes.changed()=>{if changed.is_err(){break}retry=60;},_=tokio::time::sleep(Duration::from_secs(delay))=>{}}
    }
}
