//! The installed-app list (the Start menu's "All apps") and starting its entries.
//!
//! The list is read from Windows each time it is asked for. It is never logged or written
//! to disk here.

use std::io;
use std::path::Path;

use contracts::InstalledApp;

/// Entries that start one of these are documents or web pages, not apps.
const DOCUMENT_EXTENSIONS: &[&str] = &[
    "url", "website", "htm", "html", "mht", "mhtml", "chm", "txt", "pdf", "md", "rtf", "doc",
    "docx", "xps", "log",
];

/// Read the installed-app list. Web links, documents and entries without a name or id are
/// left out.
pub fn installed_apps() -> io::Result<Vec<InstalledApp>> {
    os::installed_apps()
}

/// Start the installed app with this id, with no arguments.
pub(crate) fn launch_installed(id: &str) -> io::Result<()> {
    if id.trim().is_empty() || id.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a valid app id",
        ));
    }
    os::shell_execute(&format!("shell:AppsFolder\\{id}"))
}

/// Open the This PC folder.
pub(crate) fn open_this_pc() -> io::Result<()> {
    os::shell_execute("shell:MyComputerFolder")
}

/// Whether an entry belongs in the list: it has a name and an id, and is not a web link or
/// a document.
fn keep(name: &str, id: &str, target: Option<&Path>) -> bool {
    if name.trim().is_empty() || id.trim().is_empty() {
        return false;
    }
    if is_web_link(id) || target.is_some_and(|t| is_web_link(&t.to_string_lossy())) {
        return false;
    }
    if target.is_some_and(is_document) {
        return false;
    }
    // When the target could not be read, many ids are paths themselves.
    !(id.contains(['\\', '/']) && is_document(Path::new(id)))
}

/// Whether a shortcut passes arguments of its own.
fn has_arguments(arguments: Option<&str>) -> bool {
    arguments.is_some_and(|text| !text.trim().is_empty())
}

fn is_web_link(text: &str) -> bool {
    let text = text.trim().to_lowercase();
    text.contains("://") || text.starts_with("mailto:")
}

fn is_document(path: &Path) -> bool {
    let Some(file) = path.file_name() else {
        return false;
    };
    let file = file.to_string_lossy().to_lowercase();
    // Windows ignores trailing dots and spaces.
    let file = file.trim_end_matches(['.', ' ']);
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| DOCUMENT_EXTENSIONS.contains(&extension))
}

#[cfg(windows)]
mod os {
    use std::io;
    use std::path::PathBuf;

    use contracts::InstalledApp;
    use windows::core::{Interface, PCWSTR, PWSTR};
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::Storage::EnhancedStorage::{
        PKEY_Link_Arguments, PKEY_Link_TargetParsingPath,
    };
    use windows::Win32::System::Com::{
        CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
        COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2,
        SHGetKnownFolderItem, ShellExecuteExW, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI,
        SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SIGDN, SIGDN_NORMALDISPLAY,
        SIGDN_PARENTRELATIVEPARSING,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    use super::{has_arguments, keep};

    pub(super) fn installed_apps() -> io::Result<Vec<InstalledApp>> {
        let _com = Com::init()?;
        // Every COM object is released inside `read_list`, before COM is uninitialised.
        read_list().map_err(to_io)
    }

    fn read_list() -> windows::core::Result<Vec<InstalledApp>> {
        // SAFETY: a valid known-folder id and no access token.
        let folder: IShellItem =
            unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }?;
        // SAFETY: no bind context; the handler id is valid.
        let items: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }?;

        let mut apps = Vec::new();
        loop {
            let mut slot = [None];
            let mut fetched = 0u32;
            // SAFETY: one slot and a valid count pointer. S_FALSE (no more items) is Ok.
            unsafe { items.Next(&mut slot, Some(&mut fetched)) }?;
            let Some(item) = slot[0].take().filter(|_| fetched == 1) else {
                break;
            };
            // An entry whose name or id cannot be read is skipped, not guessed.
            let (Some(name), Some(id)) = (
                display_name(&item, SIGDN_NORMALDISPLAY),
                display_name(&item, SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            let target = link_target(&item);
            if keep(&name, &id, target.as_deref()) {
                apps.push(InstalledApp {
                    name: name.trim().to_string(),
                    id,
                    target,
                    has_arguments: has_arguments(link_arguments(&item).as_deref()),
                });
            }
        }
        Ok(apps)
    }

    fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
        // SAFETY: `item` is a live shell item; the string is freed by `take_string`.
        let text = unsafe { item.GetDisplayName(kind) }.ok()?;
        Some(take_string(text)).filter(|s| !s.is_empty())
    }

    /// The file a shortcut starts. Store apps have none.
    fn link_target(item: &IShellItem) -> Option<PathBuf> {
        let item: IShellItem2 = item.cast().ok()?;
        // SAFETY: `item` is live and the key is a valid property key.
        let text = unsafe { item.GetString(&PKEY_Link_TargetParsingPath) }.ok()?;
        Some(take_string(text))
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
    }

    /// The arguments a shortcut passes to its target. Only used to tell whether there are
    /// any; the text is dropped straight away.
    fn link_arguments(item: &IShellItem) -> Option<String> {
        let item: IShellItem2 = item.cast().ok()?;
        // SAFETY: `item` is live and the key is a valid property key.
        let text = unsafe { item.GetString(&PKEY_Link_Arguments) }.ok()?;
        Some(take_string(text))
    }

    /// Copy a shell-allocated string and free it.
    fn take_string(text: PWSTR) -> String {
        if text.is_null() {
            return String::new();
        }
        // SAFETY: the shell returned a NUL-terminated string allocated with CoTaskMemAlloc,
        // which is read once here and then freed exactly once.
        unsafe {
            let copy = String::from_utf16_lossy(text.as_wide());
            CoTaskMemFree(Some(text.0 as *const _));
            copy
        }
    }

    /// Open a shell location with no verb and no parameters. Windows shows no error dialog;
    /// its error is returned instead.
    pub(super) fn shell_execute(file: &str) -> io::Result<()> {
        let _com = Com::init()?;
        let file: Vec<u16> = file.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: `info` is fully initialised, sized correctly, and `file` outlives the call.
        unsafe { ShellExecuteExW(&mut info) }.map_err(to_io)
    }

    /// COM on the calling thread for as long as this lives.
    struct Com {
        /// Whether this call initialised COM and so must uninitialise it.
        initialised: bool,
    }

    impl Com {
        fn init() -> io::Result<Self> {
            // SAFETY: no reserved pointer; balanced by `Drop` when it succeeds.
            let result =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            if result == RPC_E_CHANGED_MODE {
                // COM is already set up on this thread in another mode; use it as it is and
                // leave uninitialising to whoever set it up.
                return Ok(Self { initialised: false });
            }
            // S_OK and S_FALSE (already initialised) both need a matching CoUninitialize.
            result.ok().map_err(to_io)?;
            Ok(Self { initialised: true })
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.initialised {
                // SAFETY: balances the successful CoInitializeEx in `init` on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    /// Win32 errors keep their code, so "not found" and "permission denied" are recognised.
    fn to_io(err: windows::core::Error) -> io::Error {
        let code = err.code().0 as u32;
        if code & 0xFFFF_0000 == 0x8007_0000 {
            io::Error::from_raw_os_error((code & 0xFFFF) as i32)
        } else {
            io::Error::other(err)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_real_list_has_entries_with_names_and_ids() {
            let apps = installed_apps().unwrap();

            assert!(!apps.is_empty());
            assert!(apps
                .iter()
                .all(|a| !a.name.trim().is_empty() && !a.id.trim().is_empty()));
        }

        #[test]
        fn the_list_can_be_read_when_com_is_already_set_up_differently() {
            // SAFETY: multithreaded COM on this test thread, balanced below.
            let outer =
                unsafe { CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            assert!(outer.is_ok(), "{outer:?}");

            let apps = installed_apps();

            // SAFETY: balances the call above.
            unsafe { CoUninitialize() };
            assert!(!apps.unwrap().is_empty());
        }

        #[test]
        fn win32_errors_keep_their_kind() {
            let not_found =
                windows::core::Error::from_hresult(windows::core::HRESULT::from_win32(2));
            assert_eq!(to_io(not_found).kind(), io::ErrorKind::NotFound);
        }
    }
}

#[cfg(not(windows))]
mod os {
    use std::io;

    use contracts::InstalledApp;

    pub(super) fn installed_apps() -> io::Result<Vec<InstalledApp>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn shell_execute(_file: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_links_are_left_out() {
        assert!(!keep("Docs site", "https://example.com", None));
        assert!(!keep(
            "Docs",
            "Docs",
            Some(Path::new("https://example.com/docs"))
        ));
        assert!(!keep("Mail us", "mailto:a@example.com", None));
    }

    #[test]
    fn documents_are_left_out() {
        for t in [
            "a.url", "a.htm", "a.html", "a.chm", "a.txt", "a.pdf", "a.md", "a.rtf", "A.PDF",
            "a.txt.",
        ] {
            assert!(!keep("Read me", "{id}", Some(Path::new(t))), "{t}");
        }
        assert!(!keep("Read me", r"{GUID}\docs\readme.txt", None));
    }

    #[test]
    fn apps_are_kept() {
        assert!(keep(
            "Chrome",
            "Chrome",
            Some(Path::new(r"C:\x\chrome.exe"))
        ));
        assert!(keep(
            "Calculator",
            "Microsoft.WindowsCalculator_x!App",
            None
        ));
        assert!(keep("Tool", r"{GUID}\tool.exe", None));
    }

    #[test]
    fn entries_without_a_name_or_id_are_left_out() {
        assert!(!keep("  ", "x", None));
        assert!(!keep("App", " ", None));
    }

    #[test]
    fn only_non_blank_arguments_count() {
        assert!(has_arguments(Some("/e,::{GUID}")));
        assert!(!has_arguments(Some("  ")));
        assert!(!has_arguments(Some("")));
        assert!(!has_arguments(None));
    }

    #[test]
    fn an_empty_or_broken_id_is_refused_before_windows_is_asked() {
        for id in ["", "  ", "a\0b"] {
            let err = launch_installed(id).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{id:?}");
        }
    }
}
