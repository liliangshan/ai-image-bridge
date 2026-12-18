use super::settings_store;
use ai_image_bridge::proxy::{Live, Totals};
use ai_image_bridge::{
    cache::Cache,
    config::{
        storage::{cos::Cos, oss::Oss, s3::S3, Failure, Verification},
        Error, Keychain, Profile, Store,
    },
    proxy::Pipeline,
    Bridge, Clock,
};
use std::{sync::Arc, time::SystemTime};
use tauri::State;
use tokio::sync::{oneshot, Mutex, OnceCell};
struct Now;
impl Clock for Now {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
#[derive(Default)]
pub struct Cloud {
    pub live: Live,
    pub report: crate::cleanup::Report,
    proof: Mutex<Verification>,
    cancel: Mutex<Option<oneshot::Sender<()>>>,
    cache: OnceCell<Arc<Cache>>,
}
const ERR: &str = "Storage";
impl Cloud {
    pub async fn restore<K: Keychain>(&self, store: &Store<K>) -> Result<(), &'static str> {
        let _guard = self.live.transition.write().await;
        let result = self.prepare(store, true).await;
        self.live
            .blocked
            .store(result.is_err(), std::sync::atomic::Ordering::Release);
        match result {
            Ok(pipeline) => {
                if pipeline.recover().await.is_err() {
                    self.live.metrics.lock().unwrap().error = 502;
                }
                self.live.pipeline.send_replace(Some(pipeline));
                Ok(())
            }
            Err(e) => {
                self.live.pipeline.send_replace(None);
                Err(e)
            }
        }
    }
    async fn prepare<K: Keychain>(
        &self,
        store: &Store<K>,
        restoring: bool,
    ) -> Result<Pipeline, &'static str> {
        let (cfg, key) = store.pipeline_snapshot(restoring).map_err(|_| ERR)?;
        let mut profile = cfg.storage.ok_or(ERR)?;
        profile.enabled = true;
        let dir = std::env::home_dir()
            .ok_or(ERR)?
            .join(ai_image_bridge::config::PROFILE_DIR);
        let cache = self
            .cache
            .get_or_try_init(|| async {
                Cache::open(&dir, cfg.upload_concurrency as usize)
                    .await
                    .map(Arc::new)
            })
            .await
            .map_err(|_| ERR)?;
        let pipeline = Pipeline::configured(
            &profile,
            &key,
            cache.clone(),
            cfg.max_image_mib as usize * 1024 * 1024,
        )
        .map_err(|_| ERR)?;
        Ok(pipeline)
    }
    // Drain outstanding image work before committing. No await between publication and swap.
    async fn commit(
        &self,
        next: Option<Pipeline>,
        publish: impl FnOnce() -> Result<(), Failure>,
    ) -> Result<(), &'static str> {
        let _exclusive = self.live.transition.write().await;
        let result = publish();
        if result.is_ok() || matches!(result, Err(Failure::Config(Error::PublishedSyncFailed))) {
            self.live.pipeline.send_replace(next);
            self.live
                .blocked
                .store(false, std::sync::atomic::Ordering::Release);
        }
        result.map_err(|e| {
            if matches!(e, Failure::NotVerified) {
                "retest"
            } else {
                ERR
            }
        })
    }
}
#[tauri::command]
pub fn metrics(cloud: State<'_, Cloud>) -> Totals {
    cloud.live.metrics.lock().unwrap().clone()
}
#[tauri::command]
pub async fn storage_state(
    state: State<'_, Mutex<Bridge>>,
) -> Result<Option<serde_json::Value>, &'static str> {
    let _lock = state.lock().await;
    settings_store()
        .and_then(|s| s.storage_view())
        .map_err(|_| ERR)
}
#[tauri::command]
pub async fn storage_clear(
    cloud: State<'_, Cloud>,
    state: State<'_, Mutex<Bridge>>,
    revision: String,
) -> Result<(), &'static str> {
    let _lock = state.lock().await;
    let mut store = settings_store().map_err(|_| ERR)?;
    let mut proof = cloud.proof.lock().await;
    proof.invalidate();
    cloud
        .commit(None, || {
            store.clear_credentials(&revision).map_err(Failure::Config)
        })
        .await
}
#[tauri::command]
pub async fn storage_cancel(cloud: State<'_, Cloud>) -> Result<(), ()> {
    if let Some(tx) = cloud.cancel.lock().await.take() {
        let _ = tx.send(());
    }
    Ok(())
}
#[tauri::command]
pub async fn storage_test(
    cloud: State<'_, Cloud>,
    mut profile: Profile,
    credentials: Option<serde_json::Value>,
    credential_mode: String,
    revision: Option<String>,
    retention_days: Option<u16>,
) -> Result<ai_image_bridge::config::storage::Report, &'static str> {
    let mut proof = cloud.proof.try_lock().map_err(|_| ERR)?;
    proof.invalidate();
    if retention_days.is_some_and(|d| !(1..=365).contains(&d)) {
        return Err(ERR);
    }
    profile.retention_days = retention_days;
    let bytes = match (credential_mode.as_str(), credentials) {
        ("keep", None) => settings_store()
            .map_err(|_| ERR)?
            .reuse_for_test(&profile, revision.as_deref().ok_or(ERR)?)
            .map_err(|_| ERR)?,
        ("replace", Some(value)) => {
            zeroize::Zeroizing::new(serde_json::to_vec(&value).map_err(|_| ERR)?)
        }
        _ => return Err(ERR),
    };
    let (tx, rx) = oneshot::channel();
    *cloud.cancel.lock().await = Some(tx);
    let store = settings_store().map_err(|_| ERR)?;
    let result = match profile.kind.as_str() {
        "aws-s3" | "s3-compatible" => {
            proof
                .tracked_test(&store, profile, bytes, S3::new, &Now, rx)
                .await
        }
        "tencent-cos" => {
            proof
                .tracked_test(&store, profile, bytes, Cos::new, &Now, rx)
                .await
        }
        "aliyun-oss" => {
            proof
                .tracked_test(&store, profile, bytes, Oss::new, &Now, rx)
                .await
        }
        _ => Err(Failure::Invalid),
    };
    cloud.cancel.lock().await.take();
    let mut report = proof.1.clone();
    report.allowed = result.is_ok();
    Ok(report)
}
#[tauri::command]
pub async fn storage_save(
    cloud: State<'_, Cloud>,
    state: State<'_, Mutex<Bridge>>,
) -> Result<(), &'static str> {
    let _lock = state.lock().await;
    let mut store = settings_store().map_err(|_| ERR)?;
    let mut proof = cloud.proof.lock().await;
    cloud.commit(None, || proof.save(&mut store, &Now)).await
}
#[tauri::command]
pub async fn storage_enable(
    cloud: State<'_, Cloud>,
    state: State<'_, Mutex<Bridge>>,
    enabled: bool,
) -> Result<(), &'static str> {
    let _lock = state.lock().await;
    let mut store = settings_store().map_err(|_| ERR)?;
    if enabled {
        let mut proof = cloud.proof.lock().await;
        let next = cloud.prepare(&store, false).await?;
        cloud
            .commit(Some(next), || proof.enable(&mut store, &Now, true))
            .await
    } else {
        let mut cfg = store.load().map_err(|_| ERR)?;
        cfg.storage.as_mut().ok_or(ERR)?.enabled = false;
        cloud
            .commit(None, || store.save(&cfg).map_err(Failure::Config))
            .await
    }
}

#[tauri::command]
pub fn request_history(
    cloud: State<'_, Cloud>,
    port: Option<u16>,
) -> Vec<ai_image_bridge::proxy::history::Entry> {
    cloud.live.history.list(port)
}
#[tauri::command]
pub fn clear_history(cloud: State<'_, Cloud>) {
    cloud.live.history.clear();
}

#[cfg(test)]
mod tests;

impl Cloud {
    async fn local_index(&self) -> Result<Arc<Cache>, &'static str> {
        if let Some(index) = self.cache.get() {
            return Ok(index.clone());
        }
        let cfg = settings_store().map_err(|_| ERR)?.load().map_err(|_| ERR)?;
        let dir = std::env::home_dir()
            .ok_or(ERR)?
            .join(ai_image_bridge::config::PROFILE_DIR);
        self.cache
            .get_or_try_init(|| async {
                Cache::open(&dir, cfg.upload_concurrency as usize)
                    .await
                    .map(Arc::new)
            })
            .await
            .cloned()
            .map_err(|_| ERR)
    }
}
#[tauri::command]
pub async fn cache_status(cloud: State<'_, Cloud>) -> Result<serde_json::Value, &'static str> {
    let stats = cloud.local_index().await?.stats().await.map_err(|_| ERR)?;
    let enabled = cloud
        .live
        .pipeline
        .borrow()
        .as_ref()
        .is_some_and(|p| p.manual.is_some());
    Ok(
        serde_json::json!({"stats":stats,"enabled":enabled,"cleanup":cloud.report.lock().unwrap().clone()}),
    )
}
#[tauri::command]
pub async fn cache_clear_local(cloud: State<'_, Cloud>) -> Result<(), &'static str> {
    let _guard = cloud.live.transition.write().await;
    cloud
        .local_index()
        .await?
        .clear_local()
        .await
        .map_err(|_| ERR)
}
#[tauri::command]
pub async fn cache_remote(
    cloud: State<'_, Cloud>,
    confirmation: Option<String>,
) -> Result<ai_image_bridge::cache::Impact, &'static str> {
    let _guard = cloud.live.transition.read().await;
    if cloud
        .live
        .blocked
        .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(ERR);
    }
    let run = cloud
        .live
        .pipeline
        .borrow()
        .as_ref()
        .and_then(|p| p.manual.clone())
        .ok_or(ERR)?;
    let confirmed = confirmation.is_some();
    let result = run(confirmation).await.map_err(|_| ERR)?;
    if confirmed {
        cloud.report.lock().unwrap().record(&result);
    }
    Ok(result)
}

#[tauri::command]
pub async fn config_transfer(
    app: tauri::AppHandle,
    cloud: State<'_, Cloud>,
    state: State<'_, Mutex<Bridge>>,
    op: String,
    raw: Option<String>,
    confirmation: Option<String>,
) -> Result<serde_json::Value, &'static str> {
    let bridge = state.lock().await;
    let store = settings_store().map_err(|_| "profileRead")?;
    if matches!(op.as_str(), "recipient" | "export") {
        use std::io::Write;
        use tauri::Manager;
        let (ext, bytes) = if op == "recipient" {
            ("aibpub", store.recipient().map_err(|_| "profileRead")?)
        } else {
            ("aib", store.share(raw.as_deref().ok_or("badRecipient")?)?)
        };
        let folder = app.path().download_dir().map_err(|_| "downloadWrite")?;
        let name = format!("Bridge-{}.{}", uuid::Uuid::new_v4().simple(), ext);
        let mut file = tempfile::NamedTempFile::new_in(&folder).map_err(|_| "downloadWrite")?;
        file.write_all(bytes.as_bytes())
            .and_then(|_| file.as_file().sync_all())
            .map_err(|_| "downloadWrite")?;
        file.persist_noclobber(folder.join(&name))
            .map_err(|_| "downloadWrite")?;
        return Ok(serde_json::Value::String(name));
    }
    let source = match op.as_str() {
        "import" => Some(
            raw.as_deref()
                .filter(|r| r.starts_with("AIB1:"))
                .ok_or(ERR)?,
        ),
        "rollback" => None,
        _ => return Err(ERR),
    };
    if confirmation.is_none() {
        return store.transfer(source, None).map_err(|error| match error {
            Error::PackageDecryption => "decryptFailed",
            Error::Keychain => "profileRead",
            _ => ERR,
        });
    }
    if !bridge.active_ports().is_empty() {
        return Err("active");
    }
    let mut proof = cloud.proof.try_lock().map_err(|_| ERR)?;
    cloud
        .commit(None, || {
            store
                .transfer(source, confirmation.as_deref())
                .map(|_| ())
                .map_err(Failure::Config)
        })
        .await?;
    proof.invalidate();
    super::tray::sync(&app, &store.load().map_err(|_| ERR)?, &bridge);
    Ok(serde_json::Value::Null)
}
