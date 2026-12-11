use std::io;
use std::path::Path;
use std::process::Command;

use crate::adapter::OsAdapter;
use crate::installed;

/// Real Windows implementation of [`OsAdapter`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsAdapter;

impl OsAdapter for WindowsAdapter {
    fn launch(&self, exe: &Path) -> io::Result<()> {
        // Direct process creation: no shell, no arguments, so nothing can be injected.
        Command::new(exe).spawn().map(|_child| ())
    }

    fn open_path(&self, path: &Path) -> io::Result<()> {
        open::that(path)
    }

    fn open_url(&self, url: &str) -> io::Result<()> {
        open::that(url)
    }

    fn launch_installed(&self, id: &str) -> io::Result<()> {
        installed::launch_installed(id)
    }

    fn open_this_pc(&self) -> io::Result<()> {
        installed::open_this_pc()
    }
}
