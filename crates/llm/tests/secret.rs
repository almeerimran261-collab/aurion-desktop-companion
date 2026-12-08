//! Key cleaning and the in-memory store. The real Credential Manager is never
//! touched.

use llm::testing::MemoryStore;
use llm::{clean_key, SecretStore};

const MESSAGE: &str = "That doesn't look like an API key. Paste it again without spaces.";

#[test]
fn surrounding_white_space_is_trimmed() {
    assert_eq!(clean_key("  gsk_abc123\r\n"), Ok("gsk_abc123".to_string()));
    let longest = "a".repeat(200);
    assert_eq!(clean_key(&longest), Ok(longest.clone()));
}

#[test]
fn anything_else_is_refused_without_repeating_it() {
    let too_long = "a".repeat(201);
    for bad in [
        "",
        "   ",
        "gsk abc",
        "gsk\tabc",
        "gsk\nabc",
        "gsk_\u{7}",
        "gsk_é",
        too_long.as_str(),
    ] {
        assert_eq!(clean_key(bad), Err(MESSAGE.to_string()), "{bad:?}");
    }
}

#[test]
fn memory_store_saves_replaces_and_deletes() {
    let store = MemoryStore::default();
    assert_eq!(store.get(), Ok(None));
    assert_eq!(store.delete(), Ok(()));
    store.set("one").unwrap();
    store.set("two").unwrap();
    assert_eq!(store.get(), Ok(Some("two".to_string())));
    assert_eq!(store.delete(), Ok(()));
    assert_eq!(store.get(), Ok(None));
}
