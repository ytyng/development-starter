//! メインウインドウをマウスカーソルのあるモニターに置く位置を計算する。座標はすべて左上原点で、
//! 単位は呼び出し側が揃える (macOS は point、Windows は物理ピクセル)。

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    /// AppKit の矩形 (左下原点・y 上向き) を、メイン画面の高さ `primary_height` を基準に左上原点へ直す。
    /// tao もメイン画面の高さで同じ変換をしているので、ウインドウの座標と揃う
    #[cfg(any(target_os = "macos", test))]
    pub fn from_appkit(x: f64, y: f64, width: f64, height: f64, primary_height: f64) -> Rect {
        Rect {
            x,
            y: primary_height - (y + height),
            width,
            height,
        }
    }

    /// 右端・下端を含まない。隣り合うモニターの境界上の点は右・下のモニターに入る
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

    /// 点から矩形までの距離の 2 乗。内側なら 0
    fn distance_squared(self, (x, y): (f64, f64)) -> f64 {
        let dx = (self.x - x).max(x - (self.x + self.width)).max(0.0);
        let dy = (self.y - y).max(y - (self.y + self.height)).max(0.0);
        dx * dx + dy * dy
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    pub bounds: Rect,
    /// メニューバーと Dock を除いた領域
    pub work_area: Rect,
}

/// 点を含むモニター。どれにも含まれなければ最も近いモニター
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

/// ウインドウが属するモニター。AppKit の NSWindow.screen と同じく、重なる面積が最も大きいモニター。
/// どのモニターとも重ならなければ、中心に最も近いモニター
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

/// ウインドウを動かす先のフレーム。動かさなくてよい場合は `None`。
///
/// ウインドウがすでにカーソルのモニターに属していれば、ユーザーが置いた位置を保つため動かさない。
/// 別のモニターにあれば、カーソルのモニターの作業領域の中央に置く。作業領域より大きい軸は作業領域の大きさに詰める。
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

    /// 内蔵ディスプレイ (メイン) の右に外部ディスプレイ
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
        // Arrange: 左端は内蔵ディスプレイにはみ出しているが、大半は外部ディスプレイにある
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
        // Arrange: 外部ディスプレイがメインで、内蔵ディスプレイがその左 (負の座標) にある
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
        // Arrange: 外部ディスプレイの下端より下で、どのモニターにも入っていない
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
        // Arrange: 下にずれた右のモニター。ウインドウの中心 (1950, 520) は右にあるが、大半は左にある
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
        // Arrange: メイン画面 (高さ 982) の右に、下端を 98 pt 下げて置いた高さ 1080 の画面。
        // AppKit では原点がメイン画面の左下なので、この画面の origin.y は -98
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
