//! Placement and sizing rules for the island window. Pure functions, no Tauri types.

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
    fn clamp_height_rejects_nan_and_negative() {
        assert_eq!(clamp_height(f64::NAN, 1000, 1.0), MIN_HEIGHT);
        assert_eq!(clamp_height(-5.0, 1000, 1.0), MIN_HEIGHT);
    }
}
