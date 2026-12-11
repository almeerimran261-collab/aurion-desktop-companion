//! Placement and sizing rules for the island window, plus the Tauri glue that applies them.

use tauri::{AppHandle, Manager, Monitor, PhysicalPosition, WebviewWindow};

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Island width, in logical pixels.
pub const WIDTH: f64 = 340.0;
/// Space between the top of the work area and the island, in logical pixels.
pub const TOP_GAP: f64 = 12.0;
/// Smallest island height, in logical pixels.
pub const MIN_HEIGHT: f64 = 40.0;
/// Tallest island, as a percent of the work area height.
pub const MAX_HEIGHT_PERCENT: u32 = 60;

fn contains(rect: &Rect, (px, py): (i32, i32)) -> bool {
    let (px, py) = (i64::from(px), i64::from(py));
    let (x, y) = (i64::from(rect.x), i64::from(rect.y));
    px >= x && px < x + i64::from(rect.width) && py >= y && py < y + i64::from(rect.height)
}

fn distance_to_centre(rect: &Rect, (px, py): (i32, i32)) -> f64 {
    let cx = f64::from(rect.x) + f64::from(rect.width) / 2.0;
    let cy = f64::from(rect.y) + f64::from(rect.height) / 2.0;
    (f64::from(px) - cx).hypot(f64::from(py) - cy)
}

/// The monitor holding the pointer, or the nearest one by distance to its
/// centre. Callers check for an empty slice first; it returns 0 then.
pub fn monitor_index_for_pointer(pointer: (i32, i32), monitors: &[Rect]) -> usize {
    if let Some(index) = monitors.iter().position(|m| contains(m, pointer)) {
        return index;
    }
    monitors
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            distance_to_centre(a, pointer).total_cmp(&distance_to_centre(b, pointer))
        })
        .map_or(0, |(index, _)| index)
}

/// The work area of the monitor holding the pointer. The monitor is chosen by its FULL
/// rectangle (`monitors`), so a pointer on the taskbar counts for the screen the taskbar is
/// on; `work_areas[i]` belongs to `monitors[i]`. `None` when there are no monitors.
pub fn work_area_for_pointer(
    pointer: (i32, i32),
    monitors: &[Rect],
    work_areas: &[Rect],
) -> Option<Rect> {
    if monitors.is_empty() {
        return None;
    }
    work_areas
        .get(monitor_index_for_pointer(pointer, monitors))
        .copied()
}

/// What a size report does to the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeStep {
    /// Minimized: leave it; showing it again re-fits the size.
    Skip,
    /// Hidden: keep the new size so the next show does not bring back an old, larger one.
    SizeOnly,
    /// Visible: take the size and re-place it on its screen.
    SizeAndPlace,
}

fn resize_step(visible: bool, minimized: bool) -> ResizeStep {
    match (visible, minimized) {
        (_, true) => ResizeStep::Skip,
        (true, false) => ResizeStep::SizeAndPlace,
        (false, false) => ResizeStep::SizeOnly,
    }
}

/// Top-left for a window centred horizontally in `work_area`, `gap` below its top.
pub fn island_position(work_area: Rect, window_width: u32, gap: u32) -> (i32, i32) {
    let spare = i64::from(work_area.width) - i64::from(window_width);
    let x = i64::from(work_area.x) + spare / 2;
    let y = i64::from(work_area.y) + i64::from(gap);
    (x as i32, y as i32)
}

/// Logical height kept between `MIN_HEIGHT` and the percent cap of the work area.
pub fn clamp_height(requested: f64, work_area_height: u32, scale: f64) -> f64 {
    if requested.is_nan() || requested < 0.0 {
        return MIN_HEIGHT;
    }
    let max = f64::from(work_area_height) / scale * f64::from(MAX_HEIGHT_PERCENT) / 100.0;
    requested.min(max).max(MIN_HEIGHT)
}

/// Top-left for the island on a monitor whose work area is `area`, at `scale`.
fn position_on(area: Rect, scale: f64) -> (i32, i32) {
    island_position(
        area,
        (WIDTH * scale).round() as u32,
        (TOP_GAP * scale).round() as u32,
    )
}

fn work_rect(monitor: &Monitor) -> Rect {
    let area = monitor.work_area();
    Rect {
        x: area.position.x,
        y: area.position.y,
        width: area.size.width,
        height: area.size.height,
    }
}

fn monitor_rect(monitor: &Monitor) -> Rect {
    Rect {
        x: monitor.position().x,
        y: monitor.position().y,
        width: monitor.size().width,
        height: monitor.size().height,
    }
}

/// The monitor holding the pointer (or the nearest one), matched by the full monitor
/// rectangle so the taskbar belongs to its own screen; the primary monitor when the pointer
/// cannot be read.
fn monitor_for_pointer(app: &AppHandle) -> Option<Monitor> {
    let monitors = app.available_monitors().ok().filter(|m| !m.is_empty());
    if let (Some(monitors), Ok(pointer)) = (&monitors, app.cursor_position()) {
        let rects: Vec<Rect> = monitors.iter().map(monitor_rect).collect();
        let index = monitor_index_for_pointer((pointer.x as i32, pointer.y as i32), &rects);
        return monitors.get(index).cloned();
    }
    app.primary_monitor()
        .ok()
        .flatten()
        .or_else(|| monitors.and_then(|m| m.into_iter().next()))
}

/// Move the main window to the top centre of the work area of the monitor holding the pointer.
pub fn place(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if let Some(monitor) = monitor_for_pointer(app) {
        place_on(&window, &monitor);
    }
}

/// Put the window at the top centre of `monitor`'s work area.
fn place_on(window: &WebviewWindow, monitor: &Monitor) {
    let (x, y) = position_on(work_rect(monitor), monitor.scale_factor());
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// Give the window the island width and `height` (logical, clamped for `monitor`).
fn size_for(window: &WebviewWindow, monitor: &Monitor, height: f64) {
    let clamped = clamp_height(
        height,
        monitor.work_area().size.height,
        monitor.scale_factor(),
    );
    let _ = window.set_size(tauri::LogicalSize::new(WIDTH, clamped));
}

/// The window's current inner height in logical pixels, if it can be read.
fn current_height(window: &WebviewWindow) -> Option<f64> {
    let size = window.inner_size().ok()?;
    let scale = window.scale_factor().ok()?;
    Some(f64::from(size.height) / scale)
}

/// The single way to bring Milo up: place, unminimize, show, best-effort focus. The window
/// keeps its current height (re-clamped for the screen it lands on), which is the last size
/// the UI reported, even one reported while it was hidden.
pub fn show(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if let Some(monitor) = monitor_for_pointer(app) {
        if let Some(height) = current_height(&window) {
            size_for(&window, &monitor, height);
        }
        place_on(&window, &monitor);
    }
    let _ = window.unminimize();
    let _ = window.show();
    // Best effort: Windows may refuse to hand over the foreground. Without focus, Esc
    // would go to the previous app.
    let _ = window.set_focus();
}

/// Set the island's height (logical pixels, clamped). A visible island is re-placed on the
/// screen it is already on (the pointer decides the screen only when it is summoned); a
/// hidden one only takes the size, so a shrink reported after a hide is not lost. A
/// minimized one is left alone.
pub fn resize(app: &AppHandle, height: f64) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let step = resize_step(
        window.is_visible().unwrap_or(false),
        window.is_minimized().unwrap_or(false),
    );
    if step == ResizeStep::Skip {
        return;
    }
    let Some(monitor) = window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| monitor_for_pointer(app))
    else {
        return;
    };
    size_for(&window, &monitor, height);
    if step == ResizeStep::SizeAndPlace {
        place_on(&window, &monitor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn r(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn pointer_on_second_monitor_picks_it() {
        let monitors = [r(0, 0, 1920, 1080), r(1920, 0, 1920, 1080)];
        assert_eq!(monitor_index_for_pointer((2500, 100), &monitors), 1);
    }

    #[test]
    fn pointer_on_monitor_left_of_primary_with_negative_origin() {
        let monitors = [r(0, 0, 1920, 1080), r(-1920, 0, 1920, 1080)];
        assert_eq!(monitor_index_for_pointer((-5, 10), &monitors), 1);
    }

    #[test]
    fn pointer_outside_all_monitors_picks_nearest() {
        let monitors = [r(0, 0, 1920, 1080), r(1920, 0, 1920, 1080)];
        assert_eq!(monitor_index_for_pointer((3900, 500), &monitors), 1);
        assert_eq!(monitor_index_for_pointer((-50, 500), &monitors), 0);
    }

    #[test]
    fn island_is_centred_with_gap() {
        assert_eq!(island_position(r(0, 0, 1920, 1040), 400, 12), (760, 12));
    }

    #[test]
    fn island_position_respects_work_area_origin() {
        assert_eq!(
            island_position(r(-1920, 40, 1920, 1040), 400, 12),
            (-1160, 52)
        );
    }

    #[test]
    fn clamp_height_caps_at_sixty_percent() {
        assert_eq!(clamp_height(5000.0, 1000, 1.0), 600.0);
    }

    #[test]
    fn clamp_height_scales_for_high_dpi() {
        assert_eq!(clamp_height(5000.0, 2000, 2.0), 600.0);
    }

    #[test]
    fn clamp_height_has_a_floor() {
        assert_eq!(clamp_height(10.0, 1000, 1.0), MIN_HEIGHT);
    }

    #[test]
    fn position_on_scales_width_and_gap_and_keeps_the_origin() {
        // 340 and 12 logical pixels become 510 and 18 at 150 percent.
        let area = r(-2880, 40, 2880, 1560);
        assert_eq!(position_on(area, 1.5), (-2880 + (2880 - 510) / 2, 58));
    }

    #[test]
    fn position_on_a_plain_monitor_matches_island_position() {
        let area = r(0, 0, 1920, 1040);
        assert_eq!(position_on(area, 1.0), island_position(area, 340, 12));
    }

    #[test]
    fn pointer_on_the_taskbar_picks_the_monitor_it_is_on() {
        // Two screens stacked; the taskbar sits at the bottom of the taller upper one, so
        // the pointer on it is outside every work area and nearer the lower screen's centre.
        let monitors = [r(0, 0, 1920, 1440), r(0, 1440, 1920, 1080)];
        let work_areas = [r(0, 0, 1920, 1400), r(0, 1440, 1920, 1080)];
        assert_eq!(
            work_area_for_pointer((960, 1430), &monitors, &work_areas),
            Some(work_areas[0])
        );
    }

    #[test]
    fn work_area_for_pointer_uses_the_monitor_holding_the_pointer() {
        let monitors = [r(0, 0, 1920, 1080), r(-1920, 0, 1920, 1080)];
        let work_areas = [r(0, 0, 1920, 1040), r(-1920, 0, 1920, 1040)];
        assert_eq!(
            work_area_for_pointer((-5, 10), &monitors, &work_areas),
            Some(work_areas[1])
        );
        assert_eq!(work_area_for_pointer((0, 0), &[], &[]), None);
    }

    #[test]
    fn a_visible_island_is_resized_and_re_placed() {
        assert_eq!(resize_step(true, false), ResizeStep::SizeAndPlace);
    }

    #[test]
    fn a_hidden_island_is_still_resized_so_the_size_is_not_lost() {
        assert_eq!(resize_step(false, false), ResizeStep::SizeOnly);
    }

    #[test]
    fn a_minimized_island_is_left_alone() {
        assert_eq!(resize_step(true, true), ResizeStep::Skip);
        assert_eq!(resize_step(false, true), ResizeStep::Skip);
    }

    #[test]
    fn clamp_height_rejects_nan_and_negative() {
        assert_eq!(clamp_height(f64::NAN, 1000, 1.0), MIN_HEIGHT);
        assert_eq!(clamp_height(-5.0, 1000, 1.0), MIN_HEIGHT);
    }
}
