use super::*;
use std::process::Command;

fn checkpoint(dir: &Path) -> Checkpoint {
    Checkpoint::new(dir.join("data.json"), 1, Duration::from_secs(3))
}

#[test]
fn reject_invalid_or_stale() {
    let dir = tempfile::tempdir().unwrap();
    let c = checkpoint(dir.path());
    c.update(Some(0), |_| Ok(1u64)).unwrap();
    assert_eq!(c.update(Some(0), |_| Ok(2u64)), Err(Error::Conflict));
    for (raw, err) in [
        ("{", Error::Invalid),
        (
            r#"{"version":2,"generation":1,"payload":5}"#,
            Error::Version,
        ),
    ] {
        fs::write(&c.path, raw).unwrap();
        assert_eq!(c.update(None, |_| Ok(2u64)), Err(err));
        assert_eq!(fs::read_to_string(&c.path).unwrap(), raw);
    }
}
#[test]
fn lock_loss_timeout_and_replaced_temp() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = checkpoint(dir.path());
    c.timeout = Duration::ZERO;
    let held = c.acquire().unwrap();
    assert_eq!(c.update(None, |_| Ok(1u64)), Err(Error::Busy));
    drop(held);
    for target in ["lock", "temp", "snapshot"] {
        let result = c.commit(
            None,
            |_| Ok(1u64),
            |phase, path| {
                if phase == "synced" {
                    let other = match target {
                        "lock" => &c.lock,
                        "temp" => path,
                        _ => &c.path,
                    };
                    if other.exists() {
                        fs::remove_file(other)?;
                    }
                    fs::write(other, b"foreign")?;
                }
                Ok(())
            },
        );
        assert_eq!(result, Err(Error::Conflict));
    }
    assert_eq!(fs::read(&c.path).unwrap(), b"foreign");
    assert!(fs::read_dir(dir.path()).unwrap().flatten().any(|e| e
        .path()
        .extension()
        .is_some_and(|x| x == "tmp")
        && fs::read(e.path()).unwrap() == b"foreign"));
}
#[test]
fn disk_full() {
    let dir = tempfile::tempdir().unwrap();
    let c = checkpoint(dir.path());
    c.update(None, |_| Ok(1u64)).unwrap();
    let result = c.commit(
        None,
        |_| Ok(2u64),
        |phase, path| {
            assert_eq!(path.parent(), Some(dir.path()));
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
            }
            assert_eq!(phase, "written");
            Err(io::ErrorKind::StorageFull.into())
        },
    );
    assert_eq!(result, Err(Error::Io(io::ErrorKind::StorageFull)));
    assert_eq!(c.read::<u64>().unwrap().unwrap().payload, 1);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
#[test]
fn process_worker() {
    let Some(dir) = std::env::var_os("BRIDGE_R29_TEST_DIR") else {
        return;
    };
    let mut c = checkpoint(Path::new(&dir));
    // Allow for four writers syncing forty commits on shared CI disks.
    c.timeout = Duration::from_secs(30);
    let mode = std::env::var("BRIDGE_R29_MODE").unwrap();
    for _ in 0..10 {
        c.commit(
            None,
            |v: Option<u64>| Ok(v.unwrap_or(0) + 1),
            |phase, _| {
                if phase == mode {
                    std::process::exit(75)
                }
                Ok(())
            },
        )
        .unwrap();
    }
}
fn worker(dir: &Path, mode: &str) -> std::process::Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "atomic_json::tests::process_worker",
            "--nocapture",
        ])
        .env("BRIDGE_R29_TEST_DIR", dir)
        .env("BRIDGE_R29_MODE", mode)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap()
}
#[test]
fn concurrent_processes() {
    let dir = tempfile::tempdir().unwrap();
    let c = checkpoint(dir.path());
    let mut children: Vec<_> = (0..4).map(|_| worker(dir.path(), "merge")).collect();
    while children
        .iter_mut()
        .any(|child| child.try_wait().unwrap().is_none())
    {
        if let Some(snapshot) = c.read::<u64>().unwrap() {
            assert_eq!(snapshot.generation, snapshot.payload);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    for child in &mut children {
        assert!(child.wait().unwrap().success())
    }
    assert_eq!(c.read::<u64>().unwrap().unwrap().payload, 40);
}
#[test]
fn abrupt_exit() {
    let dir = tempfile::tempdir().unwrap();
    let c = checkpoint(dir.path());
    c.update(None, |_| Ok(1u64)).unwrap();
    for (phase, value) in [("synced", 1), ("published", 2)] {
        assert_eq!(worker(dir.path(), phase).wait().unwrap().code(), Some(75));
        assert_eq!(c.read::<u64>().unwrap().unwrap().payload, value);
    }
    assert_eq!(c.update(Some(2), |_| Ok(3u64)), Ok(3));
}
