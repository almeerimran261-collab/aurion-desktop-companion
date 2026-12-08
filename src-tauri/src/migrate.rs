//! Carries over what the app saved under its old name, AURION. Originals are left in place.

use std::fs;
use std::io;
use std::path::Path;

/// The data folder's name before the rename.
pub const OLD_IDENTIFIER: &str = "dev.aurion.desktop";

/// Copies the settings, audit log and voice files from `old` into `new`, skipping whatever
/// `new` already has. Every item is tried; the error names the ones that failed.
pub fn copy_old_data(old: &Path, new: &Path) -> Result<(), String> {
    let failed: Vec<String> = ["settings.json", "audit.jsonl", "voice"]
        .into_iter()
        .filter_map(|name| {
            copy_item(old, new, name)
                .err()
                .map(|err| format!("{name} ({err})"))
        })
        .collect();
    if failed.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Some things saved by AURION could not be copied over: {}.",
        failed.join(", ")
    ))
}

/// Copies under a temporary name first, so an interrupted copy is never taken for a whole one.
fn copy_item(old: &Path, new: &Path, name: &str) -> io::Result<()> {
    let source = old.join(name);
    let target = new.join(name);
    if !source.exists() || target.exists() {
        return Ok(());
    }
    fs::create_dir_all(new)?;
    let part = new.join(format!("{name}.part"));
    if source.is_dir() {
        if part.exists() {
            fs::remove_dir_all(&part)?;
        }
        copy_dir(&source, &part)?;
    } else {
        fs::copy(&source, &part)?;
    }
    fs::rename(&part, &target)
}

fn copy_dir(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let to = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::copy_old_data;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap()
    }

    #[test]
    fn settings_audit_log_and_voice_files_are_copied_and_the_originals_stay() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        write(&old.join("settings.json"), "s");
        write(&old.join("audit.jsonl"), "a");
        write(&old.join("voice").join("model.bin"), "v");

        assert_eq!(copy_old_data(&old, &new), Ok(()));

        assert_eq!(read(&new.join("settings.json")), "s");
        assert_eq!(read(&new.join("audit.jsonl")), "a");
        assert_eq!(read(&new.join("voice").join("model.bin")), "v");
        assert_eq!(read(&old.join("settings.json")), "s");
    }

    #[test]
    fn what_already_exists_in_the_new_folder_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        write(&old.join("settings.json"), "old");
        write(&new.join("settings.json"), "new");

        assert_eq!(copy_old_data(&old, &new), Ok(()));

        assert_eq!(read(&new.join("settings.json")), "new");
    }

    #[test]
    fn without_an_old_folder_nothing_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("new");

        assert_eq!(copy_old_data(&dir.path().join("old"), &new), Ok(()));

        assert!(!new.exists());
    }

    #[test]
    fn a_half_finished_voice_copy_is_redone() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        write(&old.join("voice").join("model.bin"), "whole");
        write(&new.join("voice.part").join("model.bin"), "ha");

        assert_eq!(copy_old_data(&old, &new), Ok(()));

        assert_eq!(read(&new.join("voice").join("model.bin")), "whole");
        assert!(!new.join("voice.part").exists());
    }

    #[test]
    fn one_failed_item_is_reported_and_the_others_are_still_copied() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        write(&old.join("settings.json"), "s");
        write(&old.join("audit.jsonl"), "a");
        // A folder in the way of the temporary copy makes the settings copy fail.
        fs::create_dir_all(new.join("settings.json.part")).unwrap();

        let message = copy_old_data(&old, &new).unwrap_err();

        assert!(message.contains("settings.json"), "{message}");
        assert_eq!(read(&new.join("audit.jsonl")), "a");
    }
}
