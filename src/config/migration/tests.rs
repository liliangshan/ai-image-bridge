use super::*;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Default)]
struct Fake(RefCell<HashMap<String, Vec<u8>>>);
impl Keychain for Fake {
    fn put(&self, id: &str, data: &[u8]) -> Result<(), Error> {
        self.0.borrow_mut().insert(id.into(), data.to_vec());
        Ok(())
    }
    fn legacy(&self, id: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
        Ok(self.0.borrow().get(id).cloned().map(Zeroizing::new))
    }
    fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
        self.legacy(id)?.ok_or(Error::Keychain)
    }
    fn remove(&self, id: &str) -> Result<(), Error> {
        assert_eq!(id, "bridge-default");
        self.0.borrow_mut().remove(id);
        Ok(())
    }
}
fn fixture(home: &Path) -> Store<Fake> {
    let s = Store::open(home, Fake::default()).unwrap();
    s.keys.put(MASTER_KEY_ACCOUNT, &[7; 32]).unwrap();
    s.keys.put("bridge-default", b"mock-only").unwrap();
    let raw = include_str!("../../../docs/DEVELOPMENT.md")
        .split("```toml")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap()
        .replace("enabled = false", "enabled = true");
    fs::write(s.dir.join(OLD), raw).unwrap();
    let db = Connection::open(s.dir.join(DB)).unwrap();
    db.execute_batch("CREATE TABLE objects(scope BLOB,digest BLOB,object_key TEXT,last_used INTEGER,protected_until INTEGER);INSERT INTO objects VALUES(zeroblob(32),zeroblob(32),'img/bridge-01234567-89ab-4def-8123-456789abcdef',42,9999);").unwrap();
    s
}
#[test]
fn resume_and_repeat() {
    for step in [IMAGES, CONFIG, "archived", "retired"] {
        let home = tempfile::tempdir().unwrap();
        let s = fixture(home.path());
        let old = fs::read(s.dir.join(OLD)).unwrap();
        let db = fingerprint(&s.dir.join(DB)).unwrap();
        assert_eq!(
            s.migrate_with(|phase| if phase == step {
                Err(Error::FileAccess)
            } else {
                Ok(())
            }),
            Err(Error::FileAccess)
        );
        assert!(s.dir.join(JOURNAL).exists());
        s.migrate_legacy().unwrap();
        let first = fs::read(s.dir.join(CONFIG)).unwrap();
        s.migrate_legacy().unwrap();
        assert_eq!(fs::read(s.dir.join(CONFIG)).unwrap(), first);
        assert_eq!(s.keys.0.borrow().len(), 1);
        assert_eq!(s.credentials().unwrap().as_slice(), b"mock-only");
        let cfg = s.load().unwrap();
        assert_eq!(cfg.listeners.len(), 2);
        assert!(!cfg.storage.unwrap().enabled);
        let rows: Rows = s.reopen(IMAGES).unwrap();
        let row = rows.values().next().unwrap();
        assert_eq!(row.scope, "00".repeat(32));
        assert_eq!((row.last_used, row.protected_until), (42, 9999));
        assert!(row.md5.is_empty() && row.url.is_empty());
        let rollback = tempfile::tempdir().unwrap();
        for name in [OLD, DB] {
            fs::copy(
                s.dir.join(format!("{name}.bak")),
                rollback.path().join(name),
            )
            .unwrap();
        }
        assert_eq!(fs::read(rollback.path().join(OLD)).unwrap(), old);
        assert_eq!(fingerprint(&rollback.path().join(DB)).unwrap(), db);
        assert_eq!(read_rows(&rollback.path().join(DB)).unwrap().len(), 1);
    }
}
#[test]
fn fresh_missing_and_corrupt() {
    let home = tempfile::tempdir().unwrap();
    let fresh = Store::open(home.path(), Fake::default()).unwrap();
    fresh.migrate_legacy().unwrap();
    assert!(!fresh.dir.join(CONFIG).exists());
    let s = fixture(home.path());
    s.keys.remove("bridge-default").unwrap();
    s.keys.put("unrelated", b"keep").unwrap();
    assert_eq!(s.migrate_legacy(), Err(Error::Keychain));
    assert!(s.dir.join(OLD).exists());
    assert!(!s.dir.join(CONFIG).exists());
    s.keys.put("bridge-default", b"mock-only").unwrap();
    assert!(s
        .migrate_with(|phase| {
            if phase == CONFIG {
                fs::write(s.dir.join(IMAGES), b"corrupt")?;
            }
            Ok(())
        })
        .is_err());
    assert!(s.dir.join(OLD).exists() && s.dir.join(DB).exists());
    assert_eq!(s.keys.0.borrow().len(), 3);
}
