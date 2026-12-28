pub const HORIZONTAL_TAB_MIN: f64 = 52.0;
pub const HORIZONTAL_TAB_MAX: f64 = 180.0;
pub const VERTICAL_RAIL_MIN: f64 = 140.0;
pub const VERTICAL_RAIL_MAX: f64 = 420.0;
pub const VERTICAL_RAIL_DEFAULT: f64 = 220.0;
pub const VERTICAL_TAB_HEIGHT: f64 = 32.0;

/// Main-axis size of one tab given count tabs in a viewport_main-wide strip.
pub fn item_extent(count: usize, viewport_main: f64, min: f64, max: f64, shrink_to_fit: bool) -> f64 {
    if count == 0 || !shrink_to_fit {
        return max;
    }
    let ideal = viewport_main / (count as f64);
    ideal.clamp(min, max)
}

/// How far the strip can be panned before the last tab's trailing edge reaches the viewport edge.
pub fn max_offset(content_main: f64, viewport_main: f64) -> f64 {
    (content_main - viewport_main).max(0.0)
}

pub fn clamp_rail_width(width: f64) -> f64 {
    width.clamp(VERTICAL_RAIL_MIN, VERTICAL_RAIL_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_tabs_shrink_and_clamp() {
        assert_eq!(item_extent(2, 600.0, 52.0, 180.0, true), 180.0);
        assert_eq!(item_extent(6, 600.0, 52.0, 180.0, true), 100.0);
        assert_eq!(item_extent(20, 600.0, 52.0, 180.0, true), 52.0);
    }

    #[test]
    fn max_offset_never_negative() {
        assert_eq!(max_offset(300.0, 600.0), 0.0);
        assert_eq!(max_offset(900.0, 600.0), 300.0);
    }

    #[test]
    fn rail_width_clamped() {
        assert_eq!(clamp_rail_width(50.0), 140.0);
        assert_eq!(clamp_rail_width(250.0), 250.0);
        assert_eq!(clamp_rail_width(999.0), 420.0);
    }
}
