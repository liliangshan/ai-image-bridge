//! User-initiated, pinned Ed25519 release verification.
use super::{desktop::Cloud, Bridge, Mutex};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{io::Write, path::Path};
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const BAD: &str = "invalid";
type Result<T> = std::result::Result<T, &'static str>;
#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct Release {
    version: String,
    target: String,
    notes: String,
    signature: String,
}
fn target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}
fn verify(key: &[u8], bytes: &[u8], signature: &str) -> Result<()> {
    UnparsedPublicKey::new(&ED25519, key)
        .verify(bytes, &B64.decode(signature).map_err(|_| BAD)?)
        .map_err(|_| BAD)
}
fn manifest(key: &[u8], bytes: &[u8]) -> Result<Release> {
    let envelope: Value = serde_json::from_slice(bytes).map_err(|_| BAD)?;
    let payload = B64
        .decode(envelope["payload"].as_str().ok_or(BAD)?)
        .map_err(|_| BAD)?;
    verify(key, &payload, envelope["signature"].as_str().ok_or(BAD)?)?;
    let release: Release = serde_json::from_slice(&payload).map_err(|_| BAD)?;
    let version = semver::Version::parse(&release.version).map_err(|_| BAD)?;
    if release.target != target() || !version.pre.is_empty() || !version.build.is_empty() {
        return Err(BAD);
    }
    Ok(release)
}
fn package(key: &[u8], release: &Release, bytes: &[u8]) -> Result<()> {
    let mut message =
        format!("ai-image-bridge:{}:{}\n", release.target, release.version).into_bytes();
    message.extend_from_slice(bytes);
    verify(key, &message, &release.signature)
}
fn extension() -> &'static str {
    if cfg!(windows) {
        "exe"
    } else if cfg!(target_os = "linux") {
        "deb"
    } else {
        "dmg"
    }
}
fn save(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| BAD)?;
    tmp.write_all(data)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| BAD)?;
    tmp.persist(dir.join(name)).map_err(|_| BAD)?;
    Ok(())
}
fn stage(dir: &Path, key: &[u8], doc: &[u8], data: &[u8], version: &str) -> Result<()> {
    let info = manifest(key, doc)?;
    if info.version != version {
        return Err(BAD);
    }
    package(key, &info, data)?;
    save(dir, &format!("{version}.{}", extension()), data)?;
    save(dir, &format!("{version}.json"), doc)
}
fn open_verified(
    dir: &Path,
    key: &[u8],
    version: &str,
    launch: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    semver::Version::parse(version).map_err(|_| BAD)?;
    let doc = std::fs::read(dir.join(format!("{version}.json"))).map_err(|_| BAD)?;
    let info = manifest(key, &doc)?;
    if info.version != version {
        return Err(BAD);
    }
    let path = dir.join(format!("{version}.{}", extension()));
    package(key, &info, &std::fs::read(&path).map_err(|_| BAD)?)?;
    launch(&path)
}

const ROOT: &str = "https://github.com/liliangshan/ai-image-bridge/releases";
const OFFLINE: &str = "offline";
async fn fetch(url: String, limit: usize) -> Result<Vec<u8>> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|_| OFFLINE)?;
    let mut response = client.get(url).send().await.map_err(|_| OFFLINE)?;
    // GitHub resolves the latest tag, then issues a short-lived asset URL.
    for _ in 0..2 {
        if !response.status().is_redirection() {
            break;
        }
        let next = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| reqwest::Url::parse(v).ok())
            .ok_or(BAD)?;
        if next.scheme() != "https"
            || next.port().is_some()
            || !next.username().is_empty()
            || next.password().is_some()
            || !(next.as_str().starts_with(&format!("{ROOT}/download/"))
                || next.host_str() == Some("release-assets.githubusercontent.com"))
        {
            return Err(BAD);
        }
        response = client.get(next).send().await.map_err(|_| OFFLINE)?;
    }
    if !response.status().is_success() {
        return Err(OFFLINE);
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
        if data.len() + chunk.len() > limit {
            return Err(BAD);
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}
fn newer(version: &str) -> Result<bool> {
    Ok(semver::Version::parse(version).map_err(|_| BAD)?
        > semver::Version::parse(CURRENT).map_err(|_| BAD)?)
}
async fn download(dir: &Path, key: &[u8], version: &str, expected: Option<&str>) -> Result<()> {
    let root = format!("{ROOT}/download/v{version}/{}", target());
    let doc = fetch(format!("{root}.json"), 65536).await?;
    let info = manifest(key, &doc)?;
    if info.version != version || expected.is_some_and(|s| s != info.signature) {
        return Err(BAD);
    }
    let bytes = fetch(format!("{root}.{}", extension()), 256 * 1024 * 1024).await?;
    stage(dir, key, &doc, &bytes, version)
}
fn rollback(dir: &Path) -> Option<String> {
    let old = std::fs::read_to_string(dir.join("previous")).ok()?;
    (semver::Version::parse(&old).ok()? < semver::Version::parse(CURRENT).ok()?).then_some(old)
}
fn idle(
    live: &ai_image_bridge::proxy::Live,
    bridge: &Bridge,
) -> Result<tokio::sync::OwnedRwLockWriteGuard<()>> {
    if !bridge.active_ports().is_empty() {
        return Err("busy");
    }
    live.streams.clone().try_write_owned().map_err(|_| "busy")
}
fn launch(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let child = std::process::Command::new("/usr/bin/open")
        .arg(path)
        .spawn();
    #[cfg(target_os = "linux")]
    let child = std::process::Command::new("/usr/bin/xdg-open")
        .arg(path)
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let child = std::process::Command::new(path).spawn();
    child.map(|_| ()).map_err(|_| BAD)
}
#[tauri::command]
pub async fn updates(
    state: tauri::State<'_, Mutex<Bridge>>,
    cloud: tauri::State<'_, Cloud>,
    op: String,
    version: Option<String>,
    signature: Option<String>,
) -> Result<Value> {
    static SERIAL: Mutex<()> = Mutex::const_new(());
    let _serial = SERIAL.try_lock().map_err(|_| "busy")?;
    let dir = std::env::home_dir()
        .ok_or(BAD)?
        .join(ai_image_bridge::config::PROFILE_DIR)
        .join("updates");
    if op == "status" {
        return Ok(json!({"current":CURRENT,"previous":rollback(&dir)}));
    }
    let key = B64
        .decode(option_env!("BRIDGE_UPDATE_PUBLIC_KEY").ok_or("unconfigured")?)
        .map_err(|_| BAD)?;
    if key.len() != 32 {
        return Err(BAD);
    }
    if op == "check" {
        let doc = fetch(format!("{ROOT}/latest/download/{}.json", target()), 65536).await?;
        let info = manifest(&key, &doc)?;
        return Ok(if newer(&info.version)? {
            json!(info)
        } else {
            Value::Null
        });
    }
    let v = version.as_deref().ok_or(BAD)?;
    match op.as_str() {
        "prepare" if newer(v)? => {
            let expected = signature.as_deref().ok_or(BAD)?;
            std::fs::create_dir_all(&dir).map_err(|_| BAD)?;
            if !dir.symlink_metadata().map_err(|_| BAD)?.is_dir() {
                return Err(BAD);
            }
            download(&dir, &key, CURRENT, None).await?;
            download(&dir, &key, v, Some(expected)).await?;
        }
        "install" | "rollback" => {
            let bridge = state.lock().await;
            let _guard = idle(&cloud.live, &bridge)?;
            if op == "install" && newer(v)? {
                open_verified(&dir, &key, CURRENT, |_| Ok(()))?;
                save(&dir, "previous", CURRENT.as_bytes())?;
            } else if op != "rollback" || rollback(&dir).as_deref() != Some(v) {
                return Err(BAD);
            }
            open_verified(&dir, &key, v, launch)?;
        }
        _ => return Err(BAD),
    }
    Ok(Value::Null)
}
#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    #[tokio::test]
    async fn signed_upgrade_rollback_and_stream_deferral() {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
        let key = pair.public_key().as_ref();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let sign = |b: &[u8]| B64.encode(pair.sign(b).as_ref());
        let mut launches = vec![];
        for version in [CURRENT, "99.0.0"] {
            let bytes = version.as_bytes();
            let signature =
                sign(format!("ai-image-bridge:{}:{version}\n{version}", target()).as_bytes());
            let payload = serde_json::to_vec(&Release {
                version: version.into(),
                target: target(),
                notes: "fixture".into(),
                signature,
            })
            .unwrap();
            let doc = serde_json::to_vec(
                &json!({"payload":B64.encode(&payload),"signature":sign(&payload)}),
            )
            .unwrap();
            assert!(manifest(&[1; 32], &doc).is_err());
            assert!(stage(dir, key, &doc, b"changed", version).is_err());
            stage(dir, key, &doc, bytes, version).unwrap();
            assert_eq!(newer(version).unwrap(), version != CURRENT);
        }
        assert!(launches.is_empty());
        let live = ai_image_bridge::proxy::Live::default();
        let bridge = Bridge::default();
        let stream = live.streams.read().await;
        assert!(idle(&live, &bridge).is_err());
        drop(stream);
        let _lease = idle(&live, &bridge).unwrap();
        for version in ["99.0.0", CURRENT] {
            open_verified(dir, key, version, |p| {
                launches.push(std::fs::read_to_string(p).unwrap());
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(launches, ["99.0.0", CURRENT]);
        save(dir, &format!("99.0.0.{}", extension()), b"tampered").unwrap();
        assert!(open_verified(dir, key, "99.0.0", |_| panic!()).is_err());
        assert_eq!(fetch("http://127.0.0.1:1/".into(), 10).await, Err(OFFLINE));
    }
}
