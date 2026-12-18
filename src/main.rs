#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod desktop;
mod login;
mod resume;
mod tray;
mod update;
use ai_image_bridge::Bridge;

use ai_image_bridge::{
    config::{Error, ListenerConfig, Store},
    listeners::{validate, RuleError},
    proxy,
};
use tokio::sync::Mutex;

fn rule_error(e: RuleError) -> &'static str {
    match e {
        RuleError::Duplicate | RuleError::Occupied => "conflict",
        RuleError::InvalidPort | RuleError::InvalidUpstream | RuleError::SelfRoute => "invalid",
        _ => "ruleError",
    }
}

#[tauri::command]
async fn rules(
    app: tauri::AppHandle,
    cloud: tauri::State<'_, desktop::Cloud>,
    state: tauri::State<'_, Mutex<Bridge>>,
    op: String,
    old: Option<u16>,
    rule: Option<ListenerConfig>,
) -> Result<(Vec<ListenerConfig>, Vec<u16>), &'static str> {
    apply_rule(&app, &cloud, &state, &op, old, rule, None).await
}
async fn apply_rule(
    app: &tauri::AppHandle,
    cloud: &desktop::Cloud,
    state: &Mutex<Bridge>,
    op: &str,
    old: Option<u16>,
    rule: Option<ListenerConfig>,
    expected: Option<&str>,
) -> Result<(Vec<ListenerConfig>, Vec<u16>), &'static str> {
    use tauri::Manager;
    let mut bridge = state.lock().await;
    if app.state::<tray::Control>().quitting() {
        return Err("ruleError");
    }
    let mut store = settings_store().map_err(|_| "ruleError")?;
    let mut cfg = store.load().map_err(|_| "ruleError")?;
    let index = old.and_then(|port| cfg.listeners.iter().position(|r| r.port == port));
    if old.is_some() && index.is_none() {
        return Err("invalid");
    }
    if expected.is_some_and(|id| index.is_none_or(|i| cfg.listeners[i].id != id)) {
        return Err("invalid");
    }
    let live = old.is_some_and(|port| bridge.active_ports().contains(&port));
    let limit = cfg.max_body_mib as usize;
    let selected = if op == "save" {
        rule.as_ref()
    } else {
        index.map(|i| &cfg.listeners[i])
    };
    let passthrough =
        selected.is_some_and(|r| r.conversion == ai_image_bridge::config::Conversion::Off);
    if !passthrough && (op == "start" || (op == "save" && live)) {
        if cfg.requires_retest || cfg.storage.as_ref().is_some_and(|p| p.enabled) {
            cloud.restore(&store).await.map_err(|_| "retest")?;
        } else {
            let _guard = cloud.live.transition.write().await;
            cloud.live.pipeline.send_replace(None);
            cloud
                .live
                .blocked
                .store(false, std::sync::atomic::Ordering::Release);
        }
    }
    let router = || {
        proxy::router(limit * 1024 * 1024)
            .map(|app| app.layer(axum::Extension(cloud.live.clone())))
            .map_err(|_| "ruleError")
    };
    match op {
        "list" => {}
        "start" => bridge
            .start(&cfg.listeners[index.ok_or("invalid")?], router()?)
            .await
            .map_err(rule_error)?,
        "stop" => bridge
            .stop(old.ok_or("invalid")?)
            .await
            .map_err(rule_error)?,
        "remove" => {
            let removed = cfg.listeners.remove(index.ok_or("invalid")?);
            store.save(&cfg).map_err(|_| "ruleError")?;
            if live {
                bridge.stop(removed.port).await.map_err(rule_error)?;
            }
        }
        "save" => {
            let mut r = rule.ok_or("invalid")?;
            r.id = index
                .map(|i| cfg.listeners[i].id.clone())
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            if let Some(i) = index {
                let previous = &cfg.listeners[i].base_url;
                if previous
                    .split_once('?')
                    .is_some_and(|(base, _)| base == r.base_url)
                {
                    r.base_url = previous.clone();
                }
            }
            if r.name.trim().is_empty() {
                return Err("invalid");
            }
            validate(&r).map_err(rule_error)?;
            if cfg
                .listeners
                .iter()
                .any(|row| row.port == r.port && Some(row.port) != old)
            {
                return Err("conflict");
            }
            let port = r.port;
            if let Some(i) = index {
                let previous = std::mem::replace(&mut cfg.listeners[i], r);
                if live && previous.port != port {
                    bridge
                        .start(&cfg.listeners[i], router()?)
                        .await
                        .map_err(rule_error)?;
                }
                if store.save(&cfg).is_err() {
                    if live && previous.port != port {
                        let _ = bridge.stop(port).await;
                    }
                    return Err("ruleError");
                }
                if live {
                    if previous.port == port {
                        bridge
                            .edit(port, &cfg.listeners[i], router()?)
                            .await
                            .map_err(rule_error)?;
                    } else {
                        bridge.stop(previous.port).await.map_err(rule_error)?;
                    }
                }
            } else {
                cfg.listeners.push(r);
                store.save(&cfg).map_err(|_| "ruleError")?;
            }
        }
        _ => return Err("invalid"),
    }
    tray::sync(app, &cfg, &bridge);
    for listener in &mut cfg.listeners {
        if let Some(pos) = listener.base_url.find('?') {
            listener.base_url.truncate(pos);
        }
    }
    Ok((cfg.listeners, bridge.active_ports()))
}

fn settings_store() -> Result<Store<impl ai_image_bridge::config::Keychain + Send + Sync>, Error> {
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    {
        ai_image_bridge::config::master::session().map_err(|_| Error::Keychain)?;
        let store = Store::system()?;
        store.migrate_legacy()?;
        Ok(store)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        Store::open(
            &std::env::home_dir().ok_or(Error::FileAccess)?,
            LanguageOnly,
        )
    }
}
#[tauri::command]
async fn language(
    state: tauri::State<'_, Mutex<Bridge>>,
    value: Option<String>,
) -> Result<String, Error> {
    let _guard = state.lock().await;
    let mut store = settings_store()?;
    let mut settings = store.load()?;
    if let Some(choice) = value {
        settings.language = choice;
        store.save(&settings)?;
    }
    Ok(settings.language)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
struct LanguageOnly;
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
impl ai_image_bridge::config::Keychain for LanguageOnly {
    fn put(&self, _: &str, _: &[u8]) -> Result<(), Error> {
        Err(Error::Keychain)
    }
    fn get(&self, _: &str) -> Result<zeroize::Zeroizing<Vec<u8>>, Error> {
        Err(Error::Keychain)
    }
    fn remove(&self, _: &str) -> Result<(), Error> {
        Err(Error::Keychain)
    }
}

// The webview cannot provide arbitrary URLs or commands.
#[tauri::command]
async fn open_zonecode() -> Result<(), ()> {
    const URL: &str = "https://www.zhineng.dev/zh-cn/zonecode.html";
    tauri::async_runtime::spawn_blocking(|| {
        #[cfg(target_os = "macos")]
        let mut opener = std::process::Command::new("/usr/bin/open");
        #[cfg(windows)]
        let mut opener = std::process::Command::new("explorer.exe");
        #[cfg(not(any(target_os = "macos", windows)))]
        let mut opener = std::process::Command::new("/usr/bin/xdg-open");
        opener
            .arg(URL)
            .status()
            .map_err(|_| ())?
            .success()
            .then_some(())
            .ok_or(())
    })
    .await
    .map_err(|_| ())?
}
mod cleanup;
fn main() {
    use tauri::Manager;
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let Ok(_instance) = login::instance(&home.join(ai_image_bridge::config::PROFILE_DIR)) else {
        return;
    };
    tauri::Builder::default()
        .manage(Mutex::new(Bridge::default()))
        .manage(desktop::Cloud::default())
        .manage(tray::Control::default())
        .on_window_event(tray::window_event)
        .setup(|app| {
            let handle = app.handle().clone();
            tray::install(&handle);
            let cloud = app.state::<desktop::Cloud>();
            let live = cloud.live.clone();
            let report = cloud.report.clone();
            let job = tauri::async_runtime::spawn(async move {
                {
                    let state = handle.state::<Mutex<Bridge>>();
                    let mut bridge = state.lock().await;
                    if let Ok(mut store) = settings_store() {
                        if let Ok(mut cfg) = store.load() {
                            let cloud = handle.state::<desktop::Cloud>();
                            let ids = resume::consume(&mut cfg, &mut store);
                            let enabled = cfg.storage.as_ref().is_some_and(|p| p.enabled);
                            let cleanup = cfg
                                .storage
                                .as_ref()
                                .is_some_and(|p| p.retention_days.is_some());
                            let approved = !cfg.requires_retest
                                && (!enabled
                                    || ((cleanup || !ids.is_empty())
                                        && cloud.restore(&store).await.is_ok()));
                            resume::start(&mut bridge, &cfg, &ids, &live, approved).await;
                            tray::sync(&handle, &cfg, &bridge);
                        }
                    }
                }
                drop(handle);
                cleanup::schedule(live, report).await;
            });
            app.manage(job);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            update::updates,
            rules,
            tray::tray_locale,
            login::login_item,
            resume::restore_preference,
            language,
            open_zonecode,
            desktop::config_transfer,
            desktop::storage_test,
            desktop::storage_cancel,
            desktop::storage_save,
            desktop::storage_clear,
            desktop::storage_enable,
            desktop::storage_state,
            cleanup::cleanup_status,
            desktop::cache_status,
            desktop::cache_clear_local,
            desktop::cache_remote,
            desktop::request_history,
            desktop::clear_history,
            desktop::metrics
        ])
        .build(tauri::generate_context!())
        .expect("Desktop initialization failed")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = &event {
                if !app.state::<tray::Control>().ready() {
                    api.prevent_exit();
                    tray::quit(app);
                }
            }
            #[cfg(target_os = "macos")]
            if matches!(event, tauri::RunEvent::Reopen { .. }) {
                tray::show(app);
            }

            if matches!(event, tauri::RunEvent::Exit) {
                app.state::<tauri::async_runtime::JoinHandle<()>>().abort();
            }
            #[cfg(any(target_os = "macos", target_os = "linux", windows))]
            if matches!(event, tauri::RunEvent::Exit) {
                ai_image_bridge::config::master::shutdown();
            }
            #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
            let _ = event;
        });
}
