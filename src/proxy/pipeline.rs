//! Resolve all image links before committing a single upstream request.
use crate::{
    cache::{Cache, Scope},
    config::{
        storage::{cos::Cos, oss::Oss, s3::S3, Failure, Objects},
        Profile,
    },
    images::{Error, Image, Plan},
    Clock,
};
use axum::{body::Bytes, http::StatusCode};
use futures_util::{stream, StreamExt};
use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, SystemTime},
};

struct Now;
impl Clock for Now {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}
type Link<'a> =
    Pin<Box<dyn Future<Output = Result<(String, bool, SystemTime), Failure>> + Send + 'a>>;
type Recover =
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<usize, Failure>> + Send>> + Send + Sync;
type ManualFuture = Pin<Box<dyn Future<Output = Result<crate::cache::Impact, Failure>> + Send>>;
type Manual = dyn Fn(Option<String>) -> ManualFuture + Send + Sync;
type Resolve = dyn for<'a> Fn(&'a Image) -> Link<'a> + Send + Sync;
#[derive(Clone)]
pub struct Pipeline {
    pub manual: Option<Arc<Manual>>,
    pub cleanup: Option<Arc<Recover>>,
    recover: Arc<Recover>,
    resolve: Arc<Resolve>,
    pub(super) inline: bool,
    concurrency: usize,
    clock: Arc<dyn Fn() -> SystemTime + Send + Sync>,
    max: usize,
}
impl Pipeline {
    pub fn configured(
        p: &Profile,
        credentials: &[u8],
        cache: Arc<Cache>,
        max: usize,
    ) -> Result<Self, Failure> {
        if !p.enabled {
            return Err(Failure::NotVerified);
        }
        #[derive(serde::Deserialize)]
        struct Account<'a> {
            #[serde(alias = "access_key_id", alias = "secret_id")]
            access_key: &'a str,
        }
        let id: Account = serde_json::from_slice(credentials).map_err(|_| Failure::Invalid)?;
        match p.kind.as_str() {
            "aws-s3" | "s3-compatible" => {
                Self::new(p, id.access_key, cache, max, S3::new(p, credentials)?)
            }
            "tencent-cos" => Self::new(p, id.access_key, cache, max, Cos::new(p, credentials)?),
            "aliyun-oss" => Self::new(p, id.access_key, cache, max, Oss::new(p, credentials)?),
            _ => Err(Failure::Invalid),
        }
    }
    pub fn new<B: Objects + Send + 'static>(
        p: &Profile,
        account: &str,
        cache: Arc<Cache>,
        max: usize,
        store: B,
    ) -> Result<Self, Failure> {
        if !p.enabled {
            return Err(Failure::NotVerified);
        }
        let concurrency = cache.upload_limit;
        let shared = Arc::new((cache, Scope::new(p, account)?, store));
        let mut manual: Option<Arc<Manual>> = None;
        let cleanup = match p.retention_days {
            None => None,
            Some(days @ 1..=365) => {
                let retention = std::time::Duration::from_secs(u64::from(days) * 86400);
                let session = uuid::Uuid::new_v4();
                let source = shared.clone();
                manual = Some(Arc::new(move |confirmation| {
                    let source = source.clone();
                    Box::pin(async move {
                        let (cache, scope, store) = &*source;
                        cache
                            .sweep(
                                scope,
                                store,
                                &Now,
                                retention,
                                crate::cache::Action::Manual {
                                    session,
                                    confirmation,
                                },
                            )
                            .await
                    })
                }));
                let owner = shared.clone();
                let run: Arc<Recover> = Arc::new(move || {
                    let shared = owner.clone();
                    Box::pin(async move {
                        let (cache, scope, store) = &*shared;
                        cache.cleanup(scope, store, &Now, Some(retention)).await
                    })
                });
                Some(run)
            }
            _ => return Err(Failure::Invalid),
        };
        let recovery = shared.clone();
        let recover = Arc::new(
            move || -> Pin<Box<dyn Future<Output = Result<usize, Failure>> + Send>> {
                let shared = recovery.clone();
                Box::pin(async move {
                    let (cache, scope, store) = &*shared;
                    cache.reconcile(scope, store, &Now).await
                })
            },
        );
        let resolve: Arc<Resolve> = Arc::new(move |image| {
            let shared = shared.clone();
            Box::pin(async move {
                let (cache, scope, store) = &*shared;
                let (url, uploaded, expiry) =
                    cache.resolve_timed(scope, store, &Now, image).await?;
                Ok((url.into(), uploaded, expiry))
            })
        });
        Ok(Self {
            manual,
            cleanup,
            recover,
            resolve,
            concurrency,
            clock: Arc::new(SystemTime::now),
            inline: p.on_failure == "inline",
            max,
        })
    }
    pub async fn recover(&self) -> Result<usize, Failure> {
        (self.recover)().await
    }
    pub(super) async fn prepare(
        &self,
        path: &str,
        body: Bytes,
        metrics: &super::Metrics,
    ) -> Result<Bytes, StatusCode> {
        let plan = Plan::scan(path, &body, self.max).map_err(|e| match e {
            Error::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            _ => StatusCode::BAD_REQUEST,
        })?;
        metrics.lock().unwrap().images = Some(plan.count());
        if plan.images().is_empty() {
            return Ok(body);
        }
        let fallback = || {
            metrics.lock().unwrap().error = 502;
            if self.inline {
                Ok(body.clone())
            } else {
                Err(StatusCode::BAD_GATEWAY)
            }
        };
        let mut expiry = BTreeMap::new();
        let mut links = BTreeMap::new();
        // Keep work inside the request future: dropping it cancels outstanding uploads.
        let mut images = plan.images().iter();
        let mut pending = stream::FuturesUnordered::new();
        loop {
            while pending.len() < self.concurrency {
                let Some((&key, image)) = images.next() else {
                    break;
                };
                metrics.lock().unwrap().lookups += 1;
                let resolve = (self.resolve)(image);
                pending.push(async move { (key, resolve.await) });
            }
            let Some((key, result)) = pending.next().await else {
                break;
            };
            let Ok((link, uploaded, until)) = result else {
                return fallback();
            };
            let mut m = metrics.lock().unwrap();
            if !uploaded {
                m.hits += 1
            }
            expiry.insert(key, until);
            links.insert(key, link);
        }
        drop(pending);
        // One deadline for the entire refresh phase. Never retry a model POST.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        for round in 0..=2 {
            let cutoff = (self.clock)() + Duration::from_secs(301);
            if expiry.values().all(|until| *until >= cutoff) {
                let Ok(bytes) = plan.replace(&links) else {
                    return fallback();
                };
                let cutoff = (self.clock)() + Duration::from_secs(301);
                if expiry.values().any(|until| *until < cutoff)
                    || tokio::time::Instant::now() >= deadline
                {
                    return fallback();
                }
                return Ok(bytes.into());
            }
            if round == 2 {
                break;
            }
            for (key, until) in &mut expiry {
                if *until >= cutoff {
                    continue;
                }
                let refresh = (self.resolve)(&plan.images()[key]);
                let Ok(Ok((link, _, new_expiry))) =
                    tokio::time::timeout_at(deadline, refresh).await
                else {
                    return fallback();
                };

                *until = new_expiry;
                links.insert(*key, link);
            }
        }
        fallback()
    }
}

#[cfg(test)]
mod expiry_tests;
