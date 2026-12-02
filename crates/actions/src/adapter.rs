use std::io;
use std::path::Path;

/// The only door to the operating system. Real code uses `WindowsAdapter`;
/// tests use a mock so nothing is launched.
pub trait OsAdapter {
    /// Start an executable with no arguments and no shell.
    fn launch(&self, exe: &Path) -> io::Result<()>;
    /// Open a file or folder with its default handler.
    fn open_path(&self, path: &Path) -> io::Result<()>;
    /// Open an http(s) URL in the default browser.
    fn open_url(&self, url: &str) -> io::Result<()>;
}
