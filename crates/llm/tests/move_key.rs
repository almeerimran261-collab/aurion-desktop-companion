//! Moving the key saved under the app's old name. Only in-memory stores are used.

use llm::testing::MemoryStore;
use llm::{move_key, SecretStore};

fn holding(key: &str) -> MemoryStore {
    let store = MemoryStore::default();
    store.set(key).unwrap();
    store
}

#[test]
fn an_old_key_is_moved_to_the_new_place() {
    let (old, new) = (holding("old"), MemoryStore::default());
    assert_eq!(move_key(&old, &new), Ok(()));
    assert_eq!(new.get(), Ok(Some("old".to_string())));
    assert_eq!(old.get(), Ok(None));
}

#[test]
fn a_key_already_in_the_new_place_is_not_replaced() {
    let (old, new) = (holding("old"), holding("new"));
    assert_eq!(move_key(&old, &new), Ok(()));
    assert_eq!(new.get(), Ok(Some("new".to_string())));
    assert_eq!(old.get(), Ok(Some("old".to_string())));
}

#[test]
fn nothing_happens_without_an_old_key() {
    let (old, new) = (MemoryStore::default(), MemoryStore::default());
    assert_eq!(move_key(&old, &new), Ok(()));
    assert_eq!(new.get(), Ok(None));
}

struct CannotSave;

impl SecretStore for CannotSave {
    fn get(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn set(&self, _key: &str) -> Result<(), String> {
        Err("no".into())
    }
    fn delete(&self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn the_old_key_is_kept_when_it_cannot_be_saved() {
    let old = holding("old");
    assert_eq!(move_key(&old, &CannotSave), Err("no".to_string()));
    assert_eq!(old.get(), Ok(Some("old".to_string())));
}
