//! Native tray controls share the settings window's bridge and rule validation.
use super::{desktop::Cloud, settings_store, Bridge, Mutex};
use ai_image_bridge::config::Settings;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::SeqCst};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::TrayIconBuilder,
    AppHandle, Manager, Window, WindowEvent,
};
const ID: &str = "bridge";
#[derive(Default)]
pub struct Control {
    close: AtomicBool,
    exit: AtomicU8,
    locale: AtomicU8,
}
impl Control {
    pub fn quitting(&self) -> bool {
        self.exit.load(SeqCst) != 0
    }
    pub fn ready(&self) -> bool {
        self.exit.load(SeqCst) == 2
    }
    fn hide(&self, available: bool) -> bool {
        available && !self.quitting() && self.close.load(SeqCst)
    }
}
pub fn window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        let app = window.app_handle();
        if window.label() == "main"
            && app.state::<Control>().hide(app.tray_by_id(ID).is_some())
            && window.hide().is_ok()
        {
            api.prevent_close();
        }
    }
}
pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
pub fn quit(app: &AppHandle) {
    if app
        .state::<Control>()
        .exit
        .compare_exchange(0, 1, SeqCst, SeqCst)
        .is_err()
    {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<Mutex<Bridge>>();
        let mut bridge = state.lock().await;
        app.state::<tauri::async_runtime::JoinHandle<()>>().abort();
        if let Ok(mut store) = settings_store() {
            if let Ok(mut cfg) = store.load() {
                if cfg.restore_listeners {
                    super::resume::capture(&mut cfg, &bridge);
                    if store.save(&cfg).is_err() {
                        eprintln!("Listener state could not be saved");
                    }
                }
            }
        }
        bridge.shutdown().await;
        drop(bridge);
        app.state::<Control>().exit.store(2, SeqCst);
        app.exit(0);
    });
}
const TEXT: [[&str; 7]; 7] = [
    [
        "Show Settings",
        "Close to tray",
        "Running",
        "Stopped",
        "Start",
        "Stop",
        "Quit",
    ],
    [
        "显示设置",
        "关闭到托盘",
        "运行中",
        "已停止",
        "启动",
        "停止",
        "退出",
    ],
    [
        "顯示設定",
        "關閉至系統匣",
        "執行中",
        "已停止",
        "啟動",
        "停止",
        "結束",
    ],
    [
        "설정 열기",
        "닫을 때 트레이로 이동",
        "실행 중",
        "중지됨",
        "시작",
        "중지",
        "종료",
    ],
    [
        "設定を表示",
        "閉じるとトレイに格納",
        "実行中",
        "停止中",
        "開始",
        "停止",
        "終了",
    ],
    [
        "Afficher les paramètres",
        "Réduire à la fermeture",
        "En cours",
        "Arrêté",
        "Démarrer",
        "Arrêter",
        "Quitter",
    ],
    [
        "Einstellungen anzeigen",
        "Beim Schließen minimieren",
        "Aktiv",
        "Angehalten",
        "Starten",
        "Stoppen",
        "Beenden",
    ],
];
fn menu(app: &AppHandle, cfg: &Settings, active: &[u16]) -> tauri::Result<Menu<tauri::Wry>> {
    let text = TEXT[app.state::<Control>().locale.load(SeqCst) as usize];
    let menu = Menu::new(app)?;
    let add = |id: &str, title: &str| {
        menu.append(&MenuItem::with_id(app, id, title, true, None::<&str>)?)
    };
    add("bridge-show", text[0])?;
    menu.append(&CheckMenuItem::with_id(
        app,
        "bridge-hide",
        text[1],
        true,
        cfg.close_to_tray,
        None::<&str>,
    )?)?;
    for r in &cfg.listeners {
        let live = active.contains(&r.port);
        let (op, status, action) = if live {
            ("stop", text[2], text[5])
        } else {
            ("start", text[3], text[4])
        };
        add(
            &format!("bridge:{op}:{}:{}", r.port, r.id),
            &format!("{} · {status} — {action}", r.port),
        )?;
    }
    add("bridge-quit", text[6])?;
    Ok(menu)
}
pub fn sync(app: &AppHandle, cfg: &Settings, bridge: &Bridge) {
    let Some(icon) = app.tray_by_id(ID) else {
        return;
    };
    let ok = menu(app, cfg, &bridge.active_ports())
        .and_then(|m| icon.set_menu(Some(m)))
        .is_ok();
    app.state::<Control>()
        .close
        .store(ok && cfg.close_to_tray, SeqCst);
}
#[tauri::command]
pub async fn tray_locale(app: AppHandle, locale: String) {
    let state = app.state::<Mutex<Bridge>>();
    let bridge = state.lock().await;
    let lang = ["en", "zh-cn", "zh-tw", "ko", "ja", "fr", "de"]
        .iter()
        .position(|l| *l == locale)
        .unwrap_or(0);
    app.state::<Control>().locale.store(lang as u8, SeqCst);
    if let Ok(cfg) = settings_store().and_then(|s| s.load()) {
        sync(&app, &cfg, &bridge)
    }
}

pub fn install(app: &AppHandle) {
    let Some(icon) = app.default_window_icon() else {
        return;
    };
    let Ok(initial) = menu(app, &Settings::default(), &[]) else {
        return;
    };
    let _ = TrayIconBuilder::with_id(ID)
        .icon(icon.clone())
        .menu(&initial)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                "bridge-show" => show(app),
                "bridge-quit" => quit(app),
                "bridge-hide" => {
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app.state::<Mutex<Bridge>>();
                        let bridge = state.lock().await;
                        let result = settings_store().and_then(|mut store| {
                            let mut cfg = store.load()?;
                            cfg.close_to_tray = !cfg.close_to_tray;
                            store.save(&cfg)?;
                            Ok(cfg)
                        });
                        match result {
                            Ok(cfg) => sync(&app, &cfg, &bridge),
                            Err(_) => {
                                app.state::<Control>().close.store(false, SeqCst);
                                show(&app);
                            }
                        }
                    });
                }
                _ => {
                    let mut parts = id.splitn(4, ':');
                    let (Some("bridge"), Some(op @ ("start" | "stop")), Some(port), Some(rule)) =
                        (parts.next(), parts.next(), parts.next(), parts.next())
                    else {
                        return;
                    };
                    let Ok(port) = port.parse::<u16>() else {
                        return;
                    };
                    let (app, op, rule) = (app.clone(), op.to_owned(), rule.to_owned());
                    tauri::async_runtime::spawn(async move {
                        let result = super::apply_rule(
                            &app,
                            &app.state::<Cloud>(),
                            &app.state::<Mutex<Bridge>>(),
                            &op,
                            Some(port),
                            None,
                            Some(&rule),
                        )
                        .await;
                        if result.is_err() {
                            show(&app);
                        }
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.eval("void refresh()");
                        }
                    });
                }
            }
        })
        .build(app);
}

#[tokio::test]
async fn close_policy_preserves_stream_and_quit_releases_both_ports() {
    use ai_image_bridge::config::ListenerConfig;
    use axum::{
        body::{Body, Bytes},
        Router,
    };
    use std::{net::Ipv4Addr, sync::Arc};
    use tokio::{net::TcpListener, sync::Notify};
    let control = Control::default();
    assert!(!control.hide(true));
    control.close.store(true, SeqCst);
    assert!(!control.hide(false));
    let state = Mutex::new(Bridge::default());
    let resume = Arc::new(Notify::new());
    let signal = resume.clone();
    let router = Router::new().fallback(move || {
        let signal = signal.clone();
        async move {
            let events = futures_util::stream::unfold((0, signal), |(n, signal)| async move {
                if n > 1 {
                    return None;
                }
                if n == 1 {
                    signal.notified().await;
                }
                Some((
                    Ok::<_, std::convert::Infallible>(Bytes::from(format!("data: {n}\n\n"))),
                    (n + 1, signal),
                ))
            });
            (
                [("content-type", "text/event-stream")],
                Body::from_stream(events),
            )
        }
    });
    let mut ports = vec![];
    for _ in 0..2 {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let rule = ListenerConfig {
            port,
            base_url: "https://example.invalid".into(),
            ..Default::default()
        };
        state
            .lock()
            .await
            .start(&rule, router.clone())
            .await
            .unwrap();
        ports.push(port);
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(5))
        .build()
        .unwrap();
    let mut stream = client
        .get(format!("http://127.0.0.1:{}", ports[0]))
        .send()
        .await
        .unwrap();
    assert_eq!(stream.chunk().await.unwrap().unwrap(), "data: 0\n\n");
    assert!(control.hide(true));
    assert_eq!(state.lock().await.active_ports().len(), 2);
    state.lock().await.stop(ports[1]).await.unwrap();
    assert_eq!(state.lock().await.active_ports(), vec![ports[0]]);
    state
        .lock()
        .await
        .start(
            &ListenerConfig {
                port: ports[1],
                base_url: "https://example.invalid".into(),
                ..Default::default()
            },
            router,
        )
        .await
        .unwrap();
    resume.notify_one();
    assert_eq!(stream.chunk().await.unwrap().unwrap(), "data: 1\n\n");
    drop(stream);
    drop(client);
    control.exit.store(1, SeqCst);
    assert!(!control.hide(true));
    state.lock().await.shutdown().await;
    for port in ports {
        TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
    }
}
