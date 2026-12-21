//! Numbers the showings of the main window.
//! So that a watcher that runs only while shown does not touch the window after it is hidden or
//! shown again.

// The watcher is needed only for the macOS panel. On other OSes only `end`, which clears the
// number, is called
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

#[derive(Debug, Default)]
pub struct Showing {
    /// The last number given
    counter: u64,
    /// The number of the current showing. 0 while not shown
    id: u64,
}

impl Showing {
    /// Starts a showing. Returns the number if it is a new showing. If already shown, the same
    /// showing continues, so `None`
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

/// The state of the panel and the key input at the time the watcher looked
#[derive(Debug, Clone, Copy)]
pub struct Keyboard {
    /// Whether the panel is the key window
    pub key_window: bool,
    /// Whether key input reaches the page (it is the key window and the WebView is the first
    /// responder)
    pub reaches_page: bool,
    pub siri_input_window_up: bool,
}

/// What the watcher does
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchStep {
    Nothing,
    /// Only hides Siri's input window and does not take key input
    HideSiriInputWindow,
    /// Makes key input reach the page (hides Siri's input window and makes the WebView the first
    /// responder)
    TakeKeyboard,
}

/// What the watcher of showing `watching` does. `current` is the number of the current showing.
///
/// When the panel is not the key window, it does not take key input. The user may have moved to
/// another app, and taking it would steal it from that app. The watcher can run before the
/// notification of losing the focus, so stopping the watcher on the notification alone does not
/// prevent this. If it could not become the key window when shown, it does not take it again here
/// either, and leaves it to the user to press the hotkey again or click the window.
///
/// Siri's input window takes key input even when the panel answers that it is the key window, so it
/// is cleared away at any time while it is shown.
/// Fixing a state where only the first responder is wrong is done only during `verifying_keys`
/// (right after showing)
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
        // Act / Assert: the user may have moved to another app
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
