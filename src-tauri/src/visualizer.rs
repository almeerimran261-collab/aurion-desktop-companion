//! The visualizer window: sorting and a linked list, step by step.
//!
//! Opened by a typed or spoken request (through `AppAdapter::show_visualizer`) or the tray
//! menu. The view asked for is kept in `Requested`; a new window reads it with
//! `get_visualizer_view`, an open one is told with `VIEW_EVENT`.

use std::io;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::Duration;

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

/// Run `steps` in order with `apply`, stopping at the first failure. A refused focus is not a
/// failure: Windows may decline to hand over the foreground, and the window is still shown.
pub fn run_steps(
    steps: &[Step],
    mut apply: impl FnMut(Step) -> Result<(), String>,
) -> Result<(), String> {
    for &step in steps {
        match apply(step) {
            Err(_) if step == Step::Focus => {}
            other => other?,
        }
    }
    Ok(())
}

/// How long a request from the assistant waits to hear whether the window opened. Building
/// the window waits for the main thread, which can take a while the first time.
pub const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

/// The thread that runs the event loop, recorded at start-up.
static MAIN_THREAD: OnceLock<ThreadId> = OnceLock::new();

/// Call once from `setup`, which runs on the main thread.
pub fn remember_main_thread() {
    let _ = MAIN_THREAD.set(std::thread::current().id());
}

/// Whether a caller on `current` may wait for the worker. Never on the main thread: the
/// worker needs it to build and show the window. If the main thread is unknown, don't wait.
pub fn may_wait(current: ThreadId, main: Option<ThreadId>) -> bool {
    main.is_some_and(|main| main != current)
}

/// The worker's answer, or an error if it failed, vanished or took longer than `timeout`.
pub fn wait_for(outcome: &Receiver<Result<(), String>>, timeout: Duration) -> io::Result<()> {
    match outcome.recv_timeout(timeout) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(reason)) => Err(io::Error::other(reason)),
        Err(RecvTimeoutError::Timeout) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the window took too long to open",
        )),
        Err(RecvTimeoutError::Disconnected) => {
            Err(io::Error::other("the window could not be opened"))
        }
    }
}

/// `open`, then wait (at most `OPEN_TIMEOUT`) for whether the window was built or shown.
/// For the assistant, which runs actions on worker threads. On the main thread it does not
/// wait, since the worker needs that thread; it then reports the request as accepted.
pub fn show(app: &AppHandle, view: VisualizerView) -> io::Result<()> {
    let outcome = open(app, view);
    if may_wait(std::thread::current().id(), MAIN_THREAD.get().copied()) {
        wait_for(&outcome, OPEN_TIMEOUT)
    } else {
        Ok(())
    }
}

/// Open the visualizer on `view`, or switch the open one to it and bring it to the front.
/// Closing it destroys it (Tauri's default); the next call creates it again. The returned
/// channel receives whether that worked; it may be dropped (the tray does not wait).
///
/// The view is stored at once, so a window still loading reads the newest one. Everything
/// else happens on a worker thread: on Windows, building a window from a synchronous command
/// or an event handler (the tray menu) deadlocks (wry issue 583).
pub fn open(app: &AppHandle, view: VisualizerView) -> Receiver<Result<(), String>> {
    if let Some(requested) = app.try_state::<Requested>() {
        requested.set(view);
    }
    let (tx, rx) = mpsc::channel();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Requests can overtake each other; the newest stored view is the one to show.
        let view = newest(&app, view);
        let window = app.get_webview_window(window_spec().label);
        let result = run(&app, window.as_ref(), &steps(view, window.is_some()));
        if let Err(reason) = &result {
            eprintln!("milo: could not show the visualizer: {reason}");
        }
        // Nobody may be waiting (the tray, or a request that timed out).
        let _ = tx.send(result);
    });
    rx
}

fn newest(app: &AppHandle, fallback: VisualizerView) -> VisualizerView {
    app.try_state::<Requested>().map_or(fallback, |r| r.get())
}

fn run(app: &AppHandle, window: Option<&WebviewWindow>, steps: &[Step]) -> Result<(), String> {
    let missing = || Err("the window is gone".to_string());
    run_steps(steps, |step| match (step, window) {
        (Step::Emit(view), _) => app
            .emit_to(window_spec().label, VIEW_EVENT, view)
            .map_err(|err| err.to_string()),
        (Step::Unminimize, Some(window)) => window.unminimize().map_err(|err| err.to_string()),
        (Step::Show, Some(window)) => window.show().map_err(|err| err.to_string()),
        (Step::Focus, Some(window)) => window.set_focus().map_err(|err| err.to_string()),
        (Step::Build, _) => build(app),
        (_, None) => missing(),
    })
}

fn build(app: &AppHandle) -> Result<(), String> {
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
            // Best effort, as in `run_steps`.
            let _ = window.set_focus();
            Ok(())
        }
        Err(err) => match app.get_webview_window(spec.label) {
            // Another request built it in the meantime: switch that one to the newest view.
            Some(window) => {
                let view = newest(app, VisualizerView::default());
                run(app, Some(&window), &steps(view, true))
            }
            None => Err(err.to_string()),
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

    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use super::{
        may_wait, run_steps, steps, wait_for, window_spec, AppAdapter, Requested, Step, WindowSpec,
    };

    #[test]
    fn steps_stop_at_the_first_failure_and_report_it() {
        let mut done = Vec::new();
        let result = run_steps(&steps(VisualizerView::Bubble, true), |step| {
            done.push(step);
            if step == Step::Unminimize {
                Err("no".into())
            } else {
                Ok(())
            }
        });

        assert_eq!(result, Err("no".to_string()));
        assert_eq!(done, [Step::Emit(VisualizerView::Bubble), Step::Unminimize]);
    }

    #[test]
    fn a_failed_build_is_reported() {
        let result = run_steps(&steps(VisualizerView::Bubble, false), |_| {
            Err("no webview".into())
        });
        assert_eq!(result, Err("no webview".to_string()));
    }

    #[test]
    fn a_refused_focus_still_counts_as_shown() {
        let result = run_steps(&steps(VisualizerView::Bubble, true), |step| {
            if step == Step::Focus {
                Err("foreground refused".into())
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn the_workers_answer_is_passed_on() {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(())).unwrap();
        assert!(wait_for(&rx, Duration::from_secs(5)).is_ok());

        let (tx, rx) = mpsc::channel();
        tx.send(Err("could not build".into())).unwrap();
        assert_eq!(
            wait_for(&rx, Duration::from_secs(5))
                .unwrap_err()
                .to_string(),
            "could not build"
        );
    }

    #[test]
    fn a_worker_that_never_answers_is_a_failure_after_the_timeout() {
        let (_tx, rx) = mpsc::channel::<Result<(), String>>();
        let started = Instant::now();

        let error = wait_for(&rx, Duration::from_millis(50)).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() >= Duration::from_millis(50));
    }

    #[test]
    fn a_worker_that_vanished_is_a_failure_at_once() {
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        drop(tx);
        assert!(wait_for(&rx, Duration::from_secs(5)).is_err());
    }

    #[test]
    fn the_main_thread_never_waits_for_the_worker() {
        let main = std::thread::current().id();
        let other = std::thread::spawn(|| std::thread::current().id())
            .join()
            .unwrap();

        assert!(!may_wait(main, Some(main)));
        assert!(may_wait(other, Some(main)));
        assert!(!may_wait(other, None));
    }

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
