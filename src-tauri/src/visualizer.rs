//! The visualizer window: sorting and a linked list, step by step.
//!
//! Opened by a typed or spoken request (through `AppAdapter::show_visualizer`) or the tray
//! menu. The view asked for is kept in `Requested`; a new window reads it with
//! `get_visualizer_view`, an open one is told with `VIEW_EVENT`.

use std::io;
use std::path::Path;
use std::sync::Mutex;

use actions::OsAdapter;
use contracts::VisualizerView;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

/// Sent to the visualizer window with the view to show. Must match `VISUALIZER_VIEW_EVENT`
/// in `ui/src/tauriApi.ts`.
pub const VIEW_EVENT: &str = "milo://visualizer-view";

/// What the visualizer window looks like, without Tauri types so it can be tested.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowSpec {
    pub label: &'static str,
    pub title: &'static str,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
}

/// A normal, titled, resizable window, apart from the island.
pub fn window_spec() -> WindowSpec {
    WindowSpec {
        label: "visualizer",
        title: "Milo Visualizer",
        width: 900.0,
        height: 640.0,
        min_width: 640.0,
        min_height: 480.0,
    }
}

/// The view most recently asked for. Managed by the app; read by `get_visualizer_view`.
#[derive(Default)]
pub struct Requested(Mutex<VisualizerView>);

impl Requested {
    pub fn get(&self) -> VisualizerView {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set(&self, view: VisualizerView) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = view;
    }
}

/// One thing `open` does to the window, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Tell the open window which view to show.
    Emit(VisualizerView),
    Unminimize,
    Show,
    Focus,
    /// Create the window; it asks for the view itself once it has loaded.
    Build,
}

/// Create the window, or reuse the open one (even a minimized or hidden one).
pub fn steps(view: VisualizerView, window_exists: bool) -> Vec<Step> {
    if window_exists {
        vec![Step::Emit(view), Step::Unminimize, Step::Show, Step::Focus]
    } else {
        vec![Step::Build]
    }
}

/// Open the visualizer on `view`, or switch the open one to it and bring it to the front.
/// Closing it destroys it (Tauri's default); the next call creates it again.
///
/// The view is stored at once, so a window still loading reads the newest one. Everything
/// else happens on a worker thread: on Windows, building a window from a synchronous command
/// or an event handler (the tray menu) deadlocks (wry issue 583), and the caller may be the
/// assistant in the middle of a command.
pub fn open(app: &AppHandle, view: VisualizerView) {
    if let Some(requested) = app.try_state::<Requested>() {
        requested.set(view);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Requests can overtake each other; the newest stored view is the one to show.
        let view = app.try_state::<Requested>().map_or(view, |r| r.get());
        let window = app.get_webview_window(window_spec().label);
        run(&app, window.as_ref(), steps(view, window.is_some()));
    });
}

fn run(app: &AppHandle, window: Option<&WebviewWindow>, steps: Vec<Step>) {
    for step in steps {
        // A failed step is not fatal: the next request tries again.
        let _ = match (step, window) {
            (Step::Emit(view), _) => app.emit_to(window_spec().label, VIEW_EVENT, view),
            (Step::Unminimize, Some(window)) => window.unminimize(),
            (Step::Show, Some(window)) => window.show(),
            // Best effort: Windows may refuse to hand over the foreground.
            (Step::Focus, Some(window)) => window.set_focus(),
            (Step::Build, _) => {
                build(app);
                Ok(())
            }
            (_, None) => Ok(()),
        };
    }
}

fn build(app: &AppHandle) {
    let spec = window_spec();
    let built = tauri::WebviewWindowBuilder::new(
        app,
        spec.label,
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title(spec.title)
    .inner_size(spec.width, spec.height)
    .min_inner_size(spec.min_width, spec.min_height)
    .resizable(true)
    .center()
    .always_on_top(false)
    .skip_taskbar(false)
    .build();
    match built {
        Ok(window) => {
            let _ = window.set_focus();
        }
        Err(err) => match app.get_webview_window(spec.label) {
            // Another request built it in the meantime: switch that one to the newest view.
            Some(window) => {
                let view = app
                    .try_state::<Requested>()
                    .map_or_else(Default::default, |r| r.get());
                run(app, Some(&window), steps(view, true));
            }
            None => eprintln!("milo: could not open the visualizer window: {err}"),
        },
    }
}

/// The app's door to the operating system: every `OsAdapter` method goes to `os`, apart
/// from `show_visualizer`, which only the app can do (it opens one of its own windows).
pub struct AppAdapter<O, S> {
    os: O,
    show: S,
}

impl<O, S> AppAdapter<O, S>
where
    O: OsAdapter,
    S: Fn(VisualizerView) -> io::Result<()>,
{
    pub fn new(os: O, show: S) -> Self {
        Self { os, show }
    }
}

impl<O, S> OsAdapter for AppAdapter<O, S>
where
    O: OsAdapter,
    S: Fn(VisualizerView) -> io::Result<()>,
{
    // Every method is written out (none falls back to a trait default), so a call the
    // assistant makes always reaches the real adapter.
    fn launch(&self, exe: &Path) -> io::Result<()> {
        self.os.launch(exe)
    }

    fn open_path(&self, path: &Path) -> io::Result<()> {
        self.os.open_path(path)
    }

    fn open_url(&self, url: &str) -> io::Result<()> {
        self.os.open_url(url)
    }

    fn launch_installed(&self, id: &str) -> io::Result<()> {
        self.os.launch_installed(id)
    }

    fn open_this_pc(&self) -> io::Result<()> {
        self.os.open_this_pc()
    }

    fn show_visualizer(&self, view: VisualizerView) -> io::Result<()> {
        (self.show)(view)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io;
    use std::path::Path;

    use actions::OsAdapter;
    use contracts::VisualizerView;

    use super::{steps, window_spec, AppAdapter, Requested, Step, WindowSpec};

    #[test]
    fn the_window_is_a_normal_resizable_window() {
        let spec = window_spec();

        assert_eq!(
            spec,
            WindowSpec {
                label: "visualizer",
                title: "Milo Visualizer",
                width: 900.0,
                height: 640.0,
                min_width: 640.0,
                min_height: 480.0,
            }
        );
        // So the island's close-to-tray and minimize handling leaves it alone.
        assert!(!crate::window::is_island_label(spec.label));
    }

    #[test]
    fn an_open_window_is_switched_to_the_view_and_brought_to_the_front() {
        assert_eq!(
            steps(VisualizerView::LinkedList, true),
            [
                Step::Emit(VisualizerView::LinkedList),
                Step::Unminimize,
                Step::Show,
                Step::Focus,
            ]
        );
    }

    #[test]
    fn without_a_window_one_is_built_and_nothing_is_sent() {
        assert_eq!(steps(VisualizerView::Insertion, false), [Step::Build]);
    }

    #[test]
    fn the_last_view_asked_for_is_kept_and_bubble_comes_first() {
        let requested = Requested::default();
        assert_eq!(requested.get(), VisualizerView::Bubble);

        requested.set(VisualizerView::Selection);
        requested.set(VisualizerView::LinkedList);

        assert_eq!(requested.get(), VisualizerView::LinkedList);
    }

    /// Records each call and fails it with a message naming the call.
    #[derive(Default)]
    struct Recorder(RefCell<Vec<String>>);

    impl Recorder {
        fn record(&self, call: String) -> io::Result<()> {
            self.0.borrow_mut().push(call.clone());
            Err(io::Error::other(call))
        }
    }

    impl OsAdapter for &Recorder {
        fn launch(&self, exe: &Path) -> io::Result<()> {
            self.record(format!("launch {}", exe.display()))
        }
        fn open_path(&self, path: &Path) -> io::Result<()> {
            self.record(format!("open_path {}", path.display()))
        }
        fn open_url(&self, url: &str) -> io::Result<()> {
            self.record(format!("open_url {url}"))
        }
        fn launch_installed(&self, id: &str) -> io::Result<()> {
            self.record(format!("launch_installed {id}"))
        }
        fn open_this_pc(&self) -> io::Result<()> {
            self.record("open_this_pc".into())
        }
        fn show_visualizer(&self, view: VisualizerView) -> io::Result<()> {
            self.record(format!("os show_visualizer {view:?}"))
        }
    }

    fn message(result: io::Result<()>) -> String {
        result
            .expect_err("the recorder fails every call")
            .to_string()
    }

    #[test]
    fn every_os_call_is_forwarded_with_its_argument_and_its_result() {
        let os = Recorder::default();
        let shown = RefCell::new(Vec::new());
        let adapter = AppAdapter::new(&os, |view| {
            shown.borrow_mut().push(view);
            Ok(())
        });

        assert_eq!(
            message(adapter.launch(Path::new("C:/a.exe"))),
            "launch C:/a.exe"
        );
        assert_eq!(
            message(adapter.open_path(Path::new("C:/b"))),
            "open_path C:/b"
        );
        assert_eq!(
            message(adapter.open_url("https://example.com/")),
            "open_url https://example.com/"
        );
        assert_eq!(
            message(adapter.launch_installed("App.Id")),
            "launch_installed App.Id"
        );
        assert_eq!(message(adapter.open_this_pc()), "open_this_pc");

        assert_eq!(
            *os.0.borrow(),
            [
                "launch C:/a.exe",
                "open_path C:/b",
                "open_url https://example.com/",
                "launch_installed App.Id",
                "open_this_pc",
            ]
        );
        assert!(shown.borrow().is_empty());
    }

    #[test]
    fn show_visualizer_goes_to_the_app_with_the_view_not_to_the_os() {
        let os = Recorder::default();
        let shown = RefCell::new(Vec::new());
        let adapter = AppAdapter::new(&os, |view| {
            shown.borrow_mut().push(view);
            Ok(())
        });

        assert!(adapter.show_visualizer(VisualizerView::Selection).is_ok());
        assert!(adapter.show_visualizer(VisualizerView::LinkedList).is_ok());

        assert_eq!(
            *shown.borrow(),
            [VisualizerView::Selection, VisualizerView::LinkedList]
        );
        assert!(os.0.borrow().is_empty());
    }

    #[test]
    fn a_failure_to_show_is_passed_back() {
        let os = Recorder::default();
        let adapter = AppAdapter::new(&os, |_| Err(io::Error::other("no window")));

        assert_eq!(
            message(adapter.show_visualizer(VisualizerView::Bubble)),
            "no window"
        );
    }
}
