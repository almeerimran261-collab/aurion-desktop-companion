use std::io;
use std::path::Path;

use contracts::VisualizerView;

/// The only door to the operating system. Real code uses `WindowsAdapter`;
/// tests use a mock so nothing is launched.
pub trait OsAdapter {
    /// Start an executable with no arguments and no shell.
    fn launch(&self, exe: &Path) -> io::Result<()>;
    /// Open a file or folder with its default handler.
    fn open_path(&self, path: &Path) -> io::Result<()>;
    /// Open an http(s) URL in the default browser.
    fn open_url(&self, url: &str) -> io::Result<()>;
    /// Start an entry of the installed-app list by its id, with no arguments.
    fn launch_installed(&self, id: &str) -> io::Result<()>;
    /// Open the This PC folder.
    fn open_this_pc(&self) -> io::Result<()>;
    /// Open Milo's visualizer window on `view`, or bring it to the front. Only the app can
    /// open its own windows, so an adapter without one says it is not supported.
    fn show_visualizer(&self, view: VisualizerView) -> io::Result<()> {
        let _ = view;
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}
