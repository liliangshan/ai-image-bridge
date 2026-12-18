//! One-shot restoration of listeners selected by stable rule ID.
use super::{settings_store, Bridge, Mutex};

use ai_image_bridge::{
    config::{Conversion, Error, Keychain, Settings, Store},
    proxy::{self, Live},
};

#[tauri::command]
pub async fn restore_preference(
    state: tauri::State<'_, Mutex<Bridge>>,
    value: Option<bool>,
) -> Result<bool, Error> {
    let _guard = state.lock().await;
    let mut store = settings_store()?;
    let mut cfg = store.load()?;
    if let Some(enabled) = value {
        cfg.restore_listeners = enabled;
        cfg.running_ids.clear();
        store.save(&cfg)?;
    }
    Ok(cfg.restore_listeners)
}
pub fn capture(cfg: &mut Settings, bridge: &Bridge) {
    let active = bridge.active_ports();
    cfg.running_ids = cfg
        .listeners
        .iter()
        .filter(|r| cfg.restore_listeners && !r.id.is_empty() && active.contains(&r.port))
        .map(|r| r.id.clone())
        .collect();
}
pub fn consume(cfg: &mut Settings, store: &mut Store<impl Keychain>) -> Vec<String> {
    let ids = std::mem::take(&mut cfg.running_ids);
    if ids.is_empty() || !cfg.restore_listeners || store.save(cfg).is_err() {
        return vec![];
    }
    ids
}
pub async fn start(
    bridge: &mut Bridge,
    cfg: &Settings,
    ids: &[String],
    live: &Live,
    approved: bool,
) {
    if !cfg.restore_listeners {
        return;
    }
    for rule in &cfg.listeners {
        if rule.id.is_empty()
            || !ids.contains(&rule.id)
            || (rule.conversion != Conversion::Off && (!approved || cfg.requires_retest))
        {
            continue;
        }
        if let Ok(router) = proxy::router(cfg.max_body_mib as usize * 1024 * 1024) {
            // Bridge validates the destination and binds only the configured loopback port.
            let _ = bridge
                .start(rule, router.layer(axum::Extension(live.clone())))
                .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ai_image_bridge::config::ListenerConfig;
    use std::net::TcpListener;
    struct Keys;
    impl Keychain for Keys {
        fn get(&self, _: &str) -> Result<zeroize::Zeroizing<Vec<u8>>, Error> {
            Ok(zeroize::Zeroizing::new(vec![1; 32]))
        }
        fn put(&self, _: &str, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn remove(&self, _: &str) -> Result<(), Error> {
            unreachable!()
        }
    }
    #[tokio::test]
    async fn restart_by_id_and_isolate_failures() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path(), Keys).unwrap();
        let mut cfg = store.load().unwrap();
        let mut bridge = Bridge::default();
        let live = Live::default();
        let sockets: Vec<_> = (0..4)
            .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
            .collect();
        for (i, s) in sockets.iter().enumerate() {
            cfg.listeners.push(ListenerConfig {
                id: format!("id{i}"),
                name: format!("rule{i}"),
                port: s.local_addr().unwrap().port(),
                base_url: "https://example.invalid".into(),
                ..Default::default()
            });
        }
        drop(sockets);
        let ids: Vec<_> = cfg.listeners.iter().map(|r| r.id.clone()).collect();
        start(&mut bridge, &cfg, &ids, &live, true).await;
        assert!(bridge.active_ports().is_empty());
        cfg.restore_listeners = true;
        start(&mut bridge, &cfg, &ids, &live, true).await;
        bridge.stop(cfg.listeners[3].port).await.unwrap();
        capture(&mut cfg, &bridge);
        assert_eq!(cfg.running_ids, ids[..3]);
        store.save(&cfg).unwrap();
        bridge.shutdown().await;
        let mut cfg = store.load().unwrap();
        let saved = consume(&mut cfg, &mut store);
        assert!(store.load().unwrap().running_ids.is_empty());
        let _busy = TcpListener::bind(("127.0.0.1", cfg.listeners[0].port)).unwrap();
        cfg.listeners[1].id = "replacement".into();
        cfg.listeners.reverse();
        let good = cfg.listeners[1].port;
        start(&mut bridge, &cfg, &saved, &live, true).await;
        assert_eq!(bridge.active_ports(), vec![good]);
        bridge.shutdown().await;
        cfg.requires_retest = true;
        start(&mut bridge, &cfg, &saved, &live, false).await;
        assert!(bridge.active_ports().is_empty());
        cfg.listeners[1].conversion = Conversion::Off;
        start(&mut bridge, &cfg, &saved, &live, false).await;
        assert_eq!(bridge.active_ports(), vec![good]);
        bridge.shutdown().await;
        cfg.listeners[1].base_url = "https://127.0.0.1".into();
        start(&mut bridge, &cfg, &saved, &live, true).await;
        assert!(bridge.active_ports().is_empty());
    }
}
