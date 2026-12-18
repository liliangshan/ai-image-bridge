use crate::config::ListenerConfig;
use axum::{
    extract::Request,
    http::StatusCode,
    middleware::{self, Next},
    Router,
};
use std::{
    collections::BTreeMap,
    net::{IpAddr, Ipv4Addr},
};
use tauri::Url;
use tokio::{net::TcpListener, sync::watch, task::JoinHandle};

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
pub enum RuleError {
    InvalidPort,
    InvalidUpstream,
    SelfRoute,
    Duplicate,
    Occupied,
    Missing,
    BindFailed,
}

pub fn validate(rule: &ListenerConfig) -> Result<Url, RuleError> {
    if rule.port == 0 {
        return Err(RuleError::InvalidPort);
    }
    let url = Url::parse(&rule.base_url).map_err(|_| RuleError::InvalidUpstream)?;
    let host = url
        .host_str()
        .ok_or(RuleError::InvalidUpstream)?
        .trim_end_matches('.');
    if host == "localhost"
        || host.ends_with(".localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| {
                let ip = ip.to_canonical();
                ip.is_loopback() || ip.is_unspecified()
            })
    {
        return Err(RuleError::SelfRoute);
    }
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
    {
        return Err(RuleError::InvalidUpstream);
    }
    Ok(url)
}

struct Running {
    target: watch::Sender<Option<(Url, ListenerConfig)>>,
    task: JoinHandle<()>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.target.send_replace(None);
        self.task.abort();
    }
}

#[derive(Default)]
pub struct Bridge {
    running: BTreeMap<u16, Running>,
}
impl Bridge {
    pub fn active_ports(&self) -> Vec<u16> {
        self.running
            .iter()
            .filter_map(|(&p, r)| (!r.task.is_finished()).then_some(p))
            .collect()
    }
    pub async fn start(&mut self, rule: &ListenerConfig, router: Router) -> Result<(), RuleError> {
        let url = validate(rule)?;
        let port = rule.port;
        if self.running.contains_key(&port) {
            return Err(RuleError::Duplicate);
        }
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AddrInUse => RuleError::Occupied,
                _ => RuleError::BindFailed,
            })?;
        let (target, rx) = watch::channel(Some((url, rule.clone())));
        // Resolve the destination per request, including on reused connections.
        let app = router.layer(middleware::from_fn(move |mut req: Request, next: Next| {
            let current = rx.borrow().clone();
            async move {
                let (url, policy) = current.ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
                req.extensions_mut().insert(policy);
                req.extensions_mut().insert(url);
                Ok::<_, StatusCode>(next.run(req).await)
            }
        }));
        let task = tokio::spawn(async move {
            let _ = axum::serve(socket, app).await;
        });
        self.running.insert(port, Running { target, task });
        Ok(())
    }
    pub async fn edit(
        &mut self,
        old: u16,
        rule: &ListenerConfig,
        router: Router,
    ) -> Result<(), RuleError> {
        let existing = self.running.get(&old).ok_or(RuleError::Missing)?;
        if old == rule.port {
            existing
                .target
                .send_replace(Some((validate(rule)?, rule.clone())));
            return Ok(());
        }
        // Bind before retiring the original socket so a failed move is non-destructive.
        self.start(rule, router).await?;
        self.stop(old).await
    }
    pub async fn stop(&mut self, port: u16) -> Result<(), RuleError> {
        let mut r = self.running.remove(&port).ok_or(RuleError::Missing)?;
        r.target.send_replace(None);
        r.task.abort();
        let _ = (&mut r.task).await;
        Ok(())
    }
    pub async fn shutdown(&mut self) {
        while let Some(&port) = self.running.keys().next() {
            let _ = self.stop(port).await;
        }
    }
}
