//! Placement and sizing rules for the island window, plus the Tauri glue that applies them.

use tauri::{AppHandle, Manager, Monitor, PhysicalPosition};

/// A rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Island width, in logical pixels.
pub const WIDTH: f64 = 400.0;
/// Space between the top of the work area and the island, in logical pixels.
pub const TOP_GAP: f64 = 12.0;
/// Smallest island height, in logical pixels.
pub const MIN_HEIGHT: f64 = 48.0;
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

/// Where the island goes: top centre of the work area holding the pointer.
fn target(pointer: (i32, i32), work_areas: &[Rect], window_width: u32, gap: u32) -> (i32, i32) {
    match work_areas.get(monitor_index_for_pointer(pointer, work_areas)) {
        Some(area) => island_position(*area, window_width, gap),
        None => (0, 0),
    }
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

/// The monitor holding the pointer (or the nearest one); the primary monitor when the
/// pointer cannot be read.
fn monitor_for_pointer(app: &AppHandle) -> Option<Monitor> {
    let monitors = app.available_monitors().ok().filter(|m| !m.is_empty());
    if let (Some(monitors), Ok(pointer)) = (&monitors, app.cursor_position()) {
        let areas: Vec<Rect> = monitors.iter().map(work_rect).collect();
        let index = monitor_index_for_pointer((pointer.x as i32, pointer.y as i32), &areas);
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
    let Some(monitor) = monitor_for_pointer(app) else {
        return;
    };
    let scale = monitor.scale_factor();
    let (x, y) = target(
        // Place on the monitor chosen above, whatever the pointer said.
        centre_of(&monitor),
        &[work_rect(&monitor)],
        (WIDTH * scale).round() as u32,
        (TOP_GAP * scale).round() as u32,
    );
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

fn centre_of(monitor: &Monitor) -> (i32, i32) {
    let area = work_rect(monitor);
    (
        area.x + (area.width / 2) as i32,
        area.y + (area.height / 2) as i32,
    )
}

/// The single way to bring Milo up: place, unminimize, show, best-effort focus.
pub fn show(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    place(app);
    let _ = window.unminimize();
    let _ = window.show();
    // Best effort: Windows may refuse to hand over the foreground. Without focus, Esc
    // would go to the previous app.
    let _ = window.set_focus();
}

/// Set the island's height (logical pixels, clamped) and re-place it. Does nothing while
/// the window is hidden.
pub fn resize(app: &AppHandle, height: f64) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if !window.is_visible().unwrap_or(false) {
        return;
    }
    let Some(monitor) = monitor_for_pointer(app) else {
        return;
    };
    let clamped = clamp_height(
        height,
        monitor.work_area().size.height,
        monitor.scale_factor(),
    );
    let _ = window.set_size(tauri::LogicalSize::new(WIDTH, clamped));
    place(app);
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
    fn target_uses_the_monitor_under_the_pointer() {
        let areas = [r(0, 0, 1920, 1040), r(-1920, 0, 1920, 1040)];
        let (x, y) = target((-100, 500), &areas, 400, 12);
        assert_eq!((x, y), (-1160, 12));
        assert!((-1920..0).contains(&x));
    }

    #[test]
    fn target_for_a_single_monitor_matches_island_position() {
        let area = r(0, 0, 1920, 1040);
        assert_eq!(
            target((10, 10), &[area], 400, 12),
            island_position(area, 400, 12)
        );
    }

    #[test]
    fn clamp_height_rejects_nan_and_negative() {
        assert_eq!(clamp_height(f64::NAN, 1000, 1.0), MIN_HEIGHT);
        assert_eq!(clamp_height(-5.0, 1000, 1.0), MIN_HEIGHT);
    }
}
