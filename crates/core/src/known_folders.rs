//! The user's well-known folders (Desktop, Documents, ...), so a model can say
//! `Documents\report.pdf` without knowing the Windows user name.

use std::collections::HashMap;
use std::path::PathBuf;

/// Folder names the model may use, each with its real location on this machine.
#[derive(Debug, Clone, Default)]
pub struct KnownFolders {
    /// Lowercase name -> path.
    folders: HashMap<String, PathBuf>,
}

impl KnownFolders {
    /// The signed-in user's folders. One that Windows does not report is left out.
    pub fn system() -> Self {
        let entries = [
            ("desktop", dirs::desktop_dir()),
            ("documents", dirs::document_dir()),
            ("downloads", dirs::download_dir()),
            ("pictures", dirs::picture_dir()),
            ("music", dirs::audio_dir()),
            ("videos", dirs::video_dir()),
        ];
        Self::new(
            entries
                .into_iter()
                .filter_map(|(name, path)| Some((name, path?)))
                .collect(),
        )
    }

    /// Names are matched without regard to case.
    pub fn new(entries: Vec<(&str, PathBuf)>) -> Self {
        Self {
            folders: entries
                .into_iter()
                .map(|(name, path)| (name.to_lowercase(), path))
                .collect(),
        }
    }

    /// If the first part of `value` is a known name, replace it with the real path. The
    /// rest must be a plain relative path, otherwise `Err` is the refusal message. Any
    /// other value is returned unchanged, for `safety` to judge.
    pub fn expand(&self, value: &str) -> Result<String, String> {
        let (head, rest) = match value.split_once(SEPARATORS) {
            Some((head, rest)) => (head, Some(rest)),
            None => (value, None),
        };
        let name = head.to_lowercase();
        let Some(folder) = self.folders.get(&name) else {
            return Ok(value.to_string());
        };

        let refused = || format!("That isn't a safe path inside {}.", capitalised(&name));
        let mut path = folder.clone();
        // A single trailing separator is ignored, so "Documents\" is the folder itself.
        if let Some(rest) = rest.filter(|rest| !rest.is_empty()) {
            let rest = rest.strip_suffix(SEPARATORS).unwrap_or(rest);
            for part in rest.split(SEPARATORS) {
                // Windows ignores trailing dots and spaces, so ".. " is "..". Trimming them
                // leaves nothing of "", "." and "..". A colon is a drive or an NTFS stream.
                if part.trim_end_matches(['.', ' ']).is_empty() || part.contains(':') {
                    return Err(refused());
                }
                path.push(part);
            }
        }
        path.into_os_string().into_string().map_err(|_| refused())
    }
}

const SEPARATORS: [char; 2] = ['\\', '/'];

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> KnownFolders {
        KnownFolders::new(vec![
            ("Downloads", PathBuf::from(r"C:\Users\me\Downloads")),
            ("documents", PathBuf::from(r"D:\OneDrive\Documents")),
        ])
    }

    #[test]
    fn a_known_first_part_becomes_the_real_path() {
        let cases = [
            ("Downloads", r"C:\Users\me\Downloads"),
            ("DOWNLOADS", r"C:\Users\me\Downloads"),
            ("Downloads\\", r"C:\Users\me\Downloads"),
            ("Downloads/", r"C:\Users\me\Downloads"),
            (r"documents\report.pdf", r"D:\OneDrive\Documents\report.pdf"),
            ("Documents/report.pdf", r"D:\OneDrive\Documents\report.pdf"),
            (r"Documents\work/q3\", r"D:\OneDrive\Documents\work\q3"),
            (
                r"Documents\my notes.txt",
                r"D:\OneDrive\Documents\my notes.txt",
            ),
            (r"Documents\.hidden", r"D:\OneDrive\Documents\.hidden"),
        ];
        for (value, expected) in cases {
            assert_eq!(folders().expand(value).as_deref(), Ok(expected), "{value}");
        }
    }

    #[test]
    fn anything_but_a_plain_relative_rest_is_refused() {
        let cases = [
            r"Documents\..\x",
            r"Documents\.. \x",
            r"Documents\..",
            r"Documents\.\x",
            r"Documents\...\x",
            r"Documents\ \x",
            "Documents/../x",
            "Documents\\\\x",
            "Documents//x",
            "Documents\\\\",
            r"Documents\a:b",
            r"Documents\C:\Windows",
            r"Documents\x\..",
        ];
        for value in cases {
            assert_eq!(
                folders().expand(value),
                Err("That isn't a safe path inside Documents.".to_string()),
                "{value}"
            );
        }
    }

    #[test]
    fn other_values_are_unchanged() {
        let cases = [
            r"C:\work",
            r"\Windows",
            r"Projects\x",
            r"\\server\share",
            r"Documents2\x",
            "Music",
            "",
        ];
        for value in cases {
            assert_eq!(folders().expand(value).as_deref(), Ok(value), "{value}");
        }
    }

    #[test]
    fn system_folders_are_absolute() {
        let system = KnownFolders::system();
        for (name, path) in &system.folders {
            assert!(path.is_absolute(), "{name}: {}", path.display());
        }
        assert!(system.folders.keys().all(|name| [
            "desktop",
            "documents",
            "downloads",
            "pictures",
            "music",
            "videos"
        ]
        .contains(&name.as_str())));
    }
}
