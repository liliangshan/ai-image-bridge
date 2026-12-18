use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering::SeqCst},
    Barrier, Mutex,
};

#[derive(Default)]
struct Fake {
    key: Mutex<Option<Secret>>,
    reads: AtomicUsize,
    inserts: AtomicUsize,
    barrier: Option<Barrier>,
    denied: bool,
}
impl Vault for Fake {
    fn read(&self) -> Result<Option<Secret>, Failure> {
        self.reads.fetch_add(1, SeqCst);
        if self.denied {
            return Err(Failure::Unavailable);
        }
        let value = self.key.lock().unwrap().clone();
        if value.is_none() {
            if let Some(gate) = &self.barrier {
                gate.wait();
            }
        }
        Ok(value)
    }
    fn insert(&self, value: &[u8]) -> Result<bool, Failure> {
        let mut key = self.key.lock().unwrap();
        if key.is_some() {
            return Ok(false);
        }
        self.inserts.fetch_add(1, SeqCst);
        *key = Some(Zeroizing::new(value.to_vec()));
        Ok(true)
    }
}
#[test]
fn concurrent_first_launch_and_restart() {
    let home = tempfile::tempdir().unwrap();
    let vault = Fake {
        barrier: Some(Barrier::new(8)),
        ..Default::default()
    };
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let master = Master::load(home.path(), &vault).unwrap();
                master
                    .with_key(|bytes| {
                        assert!(
                            bytes.len() == 32
                                && bytes == vault.key.lock().unwrap().as_ref().unwrap().as_slice()
                        )
                    })
                    .unwrap();
            });
        }
    });
    assert_eq!(vault.inserts.load(SeqCst), 1);
    let before = vault.reads.load(SeqCst);
    let session = Master::load(home.path(), &vault).unwrap();
    for _ in 0..50 {
        session.with_key(|key| assert_eq!(key.len(), 32)).unwrap();
    }
    assert_eq!(vault.reads.load(SeqCst), before + 1);
    session.clear();
    assert_eq!(session.with_key(|_| ()), Err(Failure::Closed));
}
#[test]
fn denied_and_malformed_never_create() {
    let home = tempfile::tempdir().unwrap();
    let vault = Fake {
        denied: true,
        ..Default::default()
    };
    assert!(matches!(
        Master::load(home.path(), &vault),
        Err(Failure::Unavailable)
    ));
    assert_eq!(vault.inserts.load(SeqCst), 0);
    let vault = Fake::default();
    *vault.key.lock().unwrap() = Some(Zeroizing::new(vec![1; 31]));
    assert!(matches!(
        Master::load(home.path(), &vault),
        Err(Failure::Invalid)
    ));
    assert_eq!(vault.inserts.load(SeqCst), 0);
}
#[test]
fn ciphertext_prevents_regeneration() {
    for name in ["config.json", "images.json"] {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(name);
        std::fs::write(&file, b"protected").unwrap();
        let vault = Fake::default();
        assert!(matches!(
            Master::load(home.path(), &vault),
            Err(Failure::Missing)
        ));
        assert_eq!(vault.inserts.load(SeqCst), 0);
        assert_eq!(std::fs::read(file).unwrap(), b"protected");
    }
}

#[test]
fn write_denial_and_lost_creation_never_publish_a_candidate() {
    struct Fault(bool);
    impl Vault for Fault {
        fn read(&self) -> Result<Option<Secret>, Failure> {
            Ok(None)
        }
        fn insert(&self, _: &[u8]) -> Result<bool, Failure> {
            if self.0 {
                Err(Failure::Unavailable)
            } else {
                Ok(false)
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Master::load(dir.path(), &Fault(true)),
        Err(Failure::Unavailable)
    ));
    assert!(matches!(
        Master::load(dir.path(), &Fault(false)),
        Err(Failure::Missing)
    ));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
