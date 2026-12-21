//! Computes where to place the main window on the monitor with the mouse cursor. All coordinates
//! have their origin at the top left, and the caller keeps the units consistent (points on macOS,
//! physical pixels on Windows).

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    /// Converts an AppKit rectangle (origin at the bottom left, y pointing up) to an origin at the
    /// top left, based on the height of the main screen `primary_height`.
    /// tao does the same conversion with the height of the main screen, so it matches the window's
    /// coordinates
    #[cfg(any(target_os = "macos", test))]
    pub fn from_appkit(x: f64, y: f64, width: f64, height: f64, primary_height: f64) -> Rect {
        Rect {
            x,
            y: primary_height - (y + height),
            width,
            height,
        }
    }

    /// The right and bottom edges are excluded. A point on the border between adjacent monitors
    /// belongs to the right or lower monitor
    fn contains(self, (x, y): (f64, f64)) -> bool {
        self.x <= x && x < self.x + self.width && self.y <= y && y < self.y + self.height
    }

    fn intersection_area(self, other: Rect) -> f64 {
        let width = (self.x + self.width).min(other.x + other.width) - self.x.max(other.x);
        let height = (self.y + self.height).min(other.y + other.height) - self.y.max(other.y);
        width.max(0.0) * height.max(0.0)
    }

    fn center(self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// The square of the distance from the point to the rectangle. 0 if inside
    fn distance_squared(self, (x, y): (f64, f64)) -> f64 {
        let dx = (self.x - x).max(x - (self.x + self.width)).max(0.0);
        let dy = (self.y - y).max(y - (self.y + self.height)).max(0.0);
        dx * dx + dy * dy
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub bounds: Rect,
    /// The area excluding the menu bar and the Dock
    pub work_area: Rect,
}

/// The monitor containing the point. If none contains it, the nearest monitor
fn monitor_at(monitors: &[Monitor], point: (f64, f64)) -> Option<usize> {
    if let Some(index) = monitors
        .iter()
        .position(|monitor| monitor.bounds.contains(point))
    {
        return Some(index);
    }
    monitors
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            a.bounds
                .distance_squared(point)
                .total_cmp(&b.bounds.distance_squared(point))
        })
        .map(|(index, _)| index)
}

/// The monitor the window belongs to. As with AppKit's NSWindow.screen, the monitor with the
/// largest overlapping area.
/// If it overlaps no monitor, the monitor nearest to its center
fn window_monitor(monitors: &[Monitor], window: Rect) -> Option<usize> {
    let (index, area) = monitors
        .iter()
        .enumerate()
        .map(|(index, monitor)| (index, monitor.bounds.intersection_area(window)))
        .max_by(|(_, a), (_, b)| a.total_cmp(b))?;
    if area > 0.0 {
        Some(index)
    } else {
        monitor_at(monitors, window.center())
    }
}

/// The frame to move the window to. `None` if it does not need to move.
///
/// If the window already belongs to the cursor's monitor, it is not moved, to keep the position the
/// user put it in.
/// If it is on another monitor, it is placed at the center of the work area of the cursor's
/// monitor. An axis larger than the work area is shrunk to the size of the work area.
pub fn place(monitors: &[Monitor], cursor: (f64, f64), window: Rect) -> Option<Rect> {
    let target = monitor_at(monitors, cursor)?;
    if window_monitor(monitors, window) == Some(target) {
        return None;
    }
    let area = monitors[target].work_area;
    let width = window.width.min(area.width);
    let height = window.height.min(area.height);
    Some(Rect {
        x: area.x + (area.width - width) / 2.0,
        y: area.y + (area.height - height) / 2.0,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn monitor(bounds: Rect, menu_bar: f64) -> Monitor {
        Monitor {
            bounds,
            work_area: rect(
                bounds.x,
                bounds.y + menu_bar,
                bounds.width,
                bounds.height - menu_bar,
            ),
        }
    }

    /// An external display to the right of the built-in display (main)
    fn builtin_and_external() -> [Monitor; 2] {
        [
            monitor(rect(0.0, 0.0, 1512.0, 982.0), 32.0),
            monitor(rect(1512.0, 0.0, 1920.0, 1080.0), 24.0),
        ]
    }

    #[test]
    fn moves_to_the_center_of_the_monitor_under_the_cursor() {
        // Arrange
        let monitors = builtin_and_external();
        let window = rect(100.0, 100.0, 600.0, 700.0);

        // Act
        let position = place(&monitors, (2000.0, 500.0), window).map(|frame| (frame.x, frame.y));

        // Assert
        let x = 1512.0 + (1920.0 - 600.0) / 2.0;
        let y = 24.0 + (1080.0 - 24.0 - 700.0) / 2.0;
        assert_eq!(position, Some((x, y)));
    }

    #[test]
    fn keeps_the_position_when_already_on_the_cursor_monitor() {
        // Arrange
        let monitors = builtin_and_external();
        let window = rect(1600.0, 50.0, 600.0, 700.0);

        // Act
        let position = place(&monitors, (3000.0, 900.0), window).map(|frame| (frame.x, frame.y));

        // Assert
        assert_eq!(position, None);
    }

    #[test]
    fn judges_the_window_by_the_largest_overlap() {
        // Arrange: the left edge sticks out onto the built-in display, but most of it is on the
        // external display
        let monitors = builtin_and_external();
        let window = rect(1400.0, 50.0, 600.0, 700.0);

        // Act
        let position = place(&monitors, (700.0, 500.0), window).map(|frame| (frame.x, frame.y));

        // Assert
        let x = (1512.0 - 600.0) / 2.0;
        let y = 32.0 + (982.0 - 32.0 - 700.0) / 2.0;
        assert_eq!(position, Some((x, y)));
    }

    #[test]
    fn monitor_with_negative_coordinates_on_the_left() {
        // Arrange: the external display is the main one, and the built-in display is to its left
        // (negative coordinates)
        let monitors = [
            monitor(rect(0.0, 0.0, 1920.0, 1080.0), 24.0),
            monitor(rect(-1512.0, 98.0, 1512.0, 982.0), 32.0),
        ];
        let window = rect(600.0, 100.0, 600.0, 700.0);

        // Act
        let position = place(&monitors, (-800.0, 400.0), window).map(|frame| (frame.x, frame.y));

        // Assert
        let x = -1512.0 + (1512.0 - 600.0) / 2.0;
        let y = 98.0 + 32.0 + (982.0 - 32.0 - 700.0) / 2.0;
        assert_eq!(position, Some((x, y)));
    }

    #[test]
    fn cursor_outside_every_monitor_uses_the_nearest_one() {
        // Arrange: below the bottom edge of the external display, not inside any monitor
        let monitors = builtin_and_external();
        let window = rect(100.0, 100.0, 600.0, 700.0);

        // Act
        let position = place(&monitors, (2500.0, 1200.0), window).map(|frame| (frame.x, frame.y));

        // Assert
        assert_eq!(
            position.map(|(x, _)| x),
            Some(1512.0 + (1920.0 - 600.0) / 2.0)
        );
    }

    #[test]
    fn window_mostly_on_another_monitor_is_moved_even_if_its_center_is_here() {
        // Arrange: a right monitor shifted down. The window's center (1950, 520) is on the right,
        // but most of it is on the left
        let monitors = [
            monitor(rect(0.0, 0.0, 1920.0, 1080.0), 24.0),
            monitor(rect(1920.0, 500.0, 1280.0, 720.0), 0.0),
        ];
        let window = rect(1650.0, 170.0, 600.0, 700.0);

        // Act
        let frame = place(&monitors, (2500.0, 800.0), window);

        // Assert
        assert_eq!(
            frame,
            Some(rect(1920.0 + (1280.0 - 600.0) / 2.0, 510.0, 600.0, 700.0))
        );
    }

    #[test]
    fn window_larger_than_the_work_area_is_shrunk_to_fit() {
        // Arrange
        let monitors = [
            monitor(rect(0.0, 0.0, 1920.0, 1080.0), 24.0),
            monitor(rect(1920.0, 0.0, 1280.0, 400.0), 30.0),
        ];
        let window = rect(100.0, 100.0, 1500.0, 700.0);

        // Act
        let frame = place(&monitors, (2000.0, 100.0), window);

        // Assert
        assert_eq!(frame, Some(rect(1920.0, 30.0, 1280.0, 370.0)));
    }

    #[test]
    fn cursor_on_the_shared_edge_belongs_to_the_right_monitor() {
        // Arrange
        let monitors = builtin_and_external();
        let window = rect(100.0, 100.0, 600.0, 700.0);

        // Act
        let position = place(&monitors, (1512.0, 500.0), window).map(|frame| (frame.x, frame.y));

        // Assert
        assert_eq!(
            position.map(|(x, _)| x),
            Some(1512.0 + (1920.0 - 600.0) / 2.0)
        );
    }

    #[test]
    fn from_appkit_flips_by_the_primary_screen_height() {
        // Arrange: a screen 1080 high to the right of the main screen (982 high), with its bottom
        // edge 98 pt lower.
        // In AppKit the origin is the bottom left of the main screen, so this screen's origin.y is
        // -98
        let primary_height = 982.0;

        // Act
        let primary = Rect::from_appkit(0.0, 0.0, 1512.0, 982.0, primary_height);
        let external = Rect::from_appkit(1512.0, -98.0, 1920.0, 1080.0, primary_height);

        // Assert
        assert_eq!(primary, rect(0.0, 0.0, 1512.0, 982.0));
        assert_eq!(external, rect(1512.0, 0.0, 1920.0, 1080.0));
    }

    #[test]
    fn no_monitor_gives_no_position() {
        assert_eq!(place(&[], (0.0, 0.0), rect(0.0, 0.0, 600.0, 700.0)), None);
    }
}
