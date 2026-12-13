//! メインウインドウの表示に番号を振る。
//! 表示中だけ動く見張りが、隠した後や出し直した後のウインドウに手を出さないようにするため。

// 見張りは macOS のパネルにだけ要る。他の OS では番号を消す `end` しか呼ばれない
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

#[derive(Debug, Default)]
pub struct Showing {
    /// 最後に振った番号
    counter: u64,
    /// 今の表示の番号。表示していない間は 0
    id: u64,
}

impl Showing {
    /// 表示を始める。新しい表示なら番号を返す。既に表示中なら同じ表示が続くので `None`
    pub fn begin(&mut self) -> Option<u64> {
        if self.id != 0 {
            return None;
        }
        self.counter += 1;
        self.id = self.counter;
        Some(self.id)
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn end(&mut self) {
        self.id = 0;
    }
}

/// 見張りが見た時点の、パネルとキー入力の状態
#[derive(Debug, Clone, Copy)]
pub struct Keyboard {
    /// パネルがキーウインドウか
    pub key_window: bool,
    /// キー入力がページに届くか (キーウインドウで、WebView が first responder)
    pub reaches_page: bool,
    pub siri_input_window_up: bool,
}

/// 見張りがすること
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchStep {
    Nothing,
    /// Siri の入力ウインドウを隠すだけで、キー入力は取らない
    HideSiriInputWindow,
    /// キー入力がページに届くようにする (Siri の入力ウインドウを隠し、WebView を first responder にする)
    TakeKeyboard,
}

/// 表示 `watching` の見張りがすること。`current` は今の表示の番号。
///
/// パネルがキーウインドウでない時は、キー入力を取らない。ユーザーが他のアプリへ移った後かもしれず、
/// 取ればそのアプリから奪うことになる。フォーカスを失った通知より先に見張りが動くことがあるので、
/// 通知で見張りを止めるだけでは防げない。表示した時にキーウインドウになれなかった場合もここでは取り直さず、
/// ユーザーがホットキーをもう一度押すかウインドウをクリックするのに任せる。
///
/// Siri の入力ウインドウは、パネルがキーウインドウだと答えていてもキー入力を奪うので、出ている間はいつでも片付ける。
/// first responder が違うだけの状態を直すのは `verifying_keys` (表示の直後) の間だけ
pub fn watch_step(
    watching: u64,
    current: u64,
    verifying_keys: bool,
    keyboard: Keyboard,
) -> WatchStep {
    if watching != current {
        return WatchStep::Nothing;
    }
    if keyboard.siri_input_window_up {
        return if keyboard.key_window {
            WatchStep::TakeKeyboard
        } else {
            WatchStep::HideSiriInputWindow
        };
    }
    if verifying_keys && keyboard.key_window && !keyboard.reaches_page {
        return WatchStep::TakeKeyboard;
    }
    WatchStep::Nothing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_showing_gets_a_new_number_and_none_is_current_while_hidden() {
        // Arrange
        let mut showing = Showing::default();

        // Act
        let before = showing.id();
        let first = showing.begin();
        let during = showing.id();
        showing.end();
        let after = showing.id();
        let second = showing.begin();

        // Assert
        assert_eq!(before, 0);
        assert_eq!(first, Some(1));
        assert_eq!(during, 1);
        assert_eq!(after, 0);
        assert_eq!(second, Some(2));
    }

    #[test]
    fn showing_again_while_shown_continues_the_same_showing() {
        // Arrange
        let mut showing = Showing::default();
        let first = showing.begin();

        // Act
        let again = showing.begin();

        // Assert
        assert_eq!(first, Some(1));
        assert_eq!(again, None);
        assert_eq!(showing.id(), 1);
    }

    const NOT_KEY: Keyboard = Keyboard {
        key_window: false,
        reaches_page: false,
        siri_input_window_up: false,
    };
    const KEY_WITH_ANOTHER_RESPONDER: Keyboard = Keyboard {
        key_window: true,
        reaches_page: false,
        siri_input_window_up: false,
    };
    const REACHES_PAGE: Keyboard = Keyboard {
        key_window: true,
        reaches_page: true,
        siri_input_window_up: false,
    };
    const SIRI_UP_OVER_KEY_PANEL: Keyboard = Keyboard {
        key_window: true,
        reaches_page: false,
        siri_input_window_up: true,
    };
    const SIRI_UP_AFTER_LOSING_KEY: Keyboard = Keyboard {
        key_window: false,
        reaches_page: false,
        siri_input_window_up: true,
    };

    #[test]
    fn a_watcher_does_nothing_once_its_showing_is_over() {
        // Act / Assert
        for keyboard in [
            SIRI_UP_OVER_KEY_PANEL,
            SIRI_UP_AFTER_LOSING_KEY,
            KEY_WITH_ANOTHER_RESPONDER,
        ] {
            assert_eq!(
                watch_step(2, 0, true, keyboard),
                WatchStep::Nothing,
                "hidden"
            );
            assert_eq!(
                watch_step(2, 3, true, keyboard),
                WatchStep::Nothing,
                "shown again"
            );
        }
    }

    #[test]
    fn the_keyboard_is_never_taken_while_the_panel_is_not_the_key_window() {
        // Act / Assert: ユーザーが他のアプリへ移った後かもしれない
        assert_eq!(watch_step(2, 2, true, NOT_KEY), WatchStep::Nothing);
        assert_eq!(watch_step(2, 2, false, NOT_KEY), WatchStep::Nothing);
        assert_eq!(
            watch_step(2, 2, true, SIRI_UP_AFTER_LOSING_KEY),
            WatchStep::HideSiriInputWindow
        );
        assert_eq!(
            watch_step(2, 2, false, SIRI_UP_AFTER_LOSING_KEY),
            WatchStep::HideSiriInputWindow
        );
    }

    #[test]
    fn a_siri_input_window_over_the_key_panel_is_always_taken_back_from() {
        // Act / Assert
        assert_eq!(
            watch_step(2, 2, true, SIRI_UP_OVER_KEY_PANEL),
            WatchStep::TakeKeyboard
        );
        assert_eq!(
            watch_step(2, 2, false, SIRI_UP_OVER_KEY_PANEL),
            WatchStep::TakeKeyboard
        );
    }

    #[test]
    fn a_key_panel_whose_keys_miss_the_page_is_fixed_only_right_after_showing() {
        // Act / Assert
        assert_eq!(
            watch_step(2, 2, true, KEY_WITH_ANOTHER_RESPONDER),
            WatchStep::TakeKeyboard
        );
        assert_eq!(
            watch_step(2, 2, false, KEY_WITH_ANOTHER_RESPONDER),
            WatchStep::Nothing
        );
    }

    #[test]
    fn nothing_is_done_while_keys_reach_the_page() {
        // Act / Assert
        assert_eq!(watch_step(2, 2, true, REACHES_PAGE), WatchStep::Nothing);
        assert_eq!(watch_step(2, 2, false, REACHES_PAGE), WatchStep::Nothing);
    }
}
