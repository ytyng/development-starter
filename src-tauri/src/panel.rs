//! macOS: makes the main window a panel that receives key input without activating the app.
//!
//! A normal window has to activate the app to receive key input, and if another app is full screen
//! the Space switches. A nonactivating NSPanel can receive key input without activating the app,
//! and can also be shown above full-screen apps. When hidden, key input goes back to the original
//! app.
//!
//! Tauri cannot create an NSPanel, so the class of the NSWindow it created is swapped at run time.

use objc2::ffi::{class_getInstanceSize, object_setClass};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use std::ffi::c_void;
use std::sync::OnceLock;

/// NSWindowStyleMaskNonactivatingPanel
const STYLE_NONACTIVATING_PANEL: usize = 1 << 7;
/// Shown on every Space | not moved by Mission Control | shown above full-screen apps
const COLLECTION_BEHAVIOR: usize = (1 << 0) | (1 << 4) | (1 << 8);
/// One above the menu bar (`NSMainMenuWindowLevel + 1`). In front of the Dock and full-screen
/// windows
const LEVEL: isize = 25;

/// The radius of the rounded corners (points). A window without a title bar has square corners, so
/// the content is clipped round
const CORNER_RADIUS: f64 = 12.0;
/// Part of the class name of Siri's input window that macOS 27 shows inside the app (Siri's mark
/// appears next to the input field).
/// While this is the key window, all key input goes to it even though the panel answers that it is
/// the key window
const SIRI_INPUT_WINDOW: &str = "CampoLightweightUIHost";

extern "C-unwind" fn can_become_key_window(_: &AnyObject, _: Sel) -> Bool {
    Bool::YES
}

/// A subclass of NSPanel that can receive key input. A panel without a title bar cannot by default,
/// so make it able to regardless of the window's appearance
fn panel_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"DevelopmentStarterPanel", class!(NSPanel))
            .expect("the class name is not taken");
        // SAFETY: `canBecomeKeyWindow` takes no arguments and returns BOOL, matching the function's
        // type
        unsafe {
            builder.add_method(
                sel!(canBecomeKeyWindow),
                can_become_key_window as extern "C-unwind" fn(_, _) -> _,
            );
        }
        builder.register()
    })
}

/// Makes the window a panel. `true` if it could.
///
/// # Safety
///
/// `ns_window` is a live NSWindow, and this must be called from the main thread.
pub unsafe fn convert(ns_window: *mut c_void) -> bool {
    let window = ns_window.cast::<AnyObject>();
    // The window object is tao's TaoWindow, which is an NSWindow with tao's data (`focusable`)
    // added after it.
    // If NSPanel is larger than NSWindow, after the swap NSPanel would use that data's area as its
    // own.
    // After the swap, TaoWindow's methods (`canBecomeKeyWindow` / `canBecomeMainWindow` /
    // `sendEvent:`) are no longer called, and `focusable` can no longer be looked up from the
    // class. tao's `set_focusable` (Tauri's `set_focusable`) looks it up by name, so calling it
    // after the swap crashes. This app does not call it
    // SAFETY: both are registered classes
    let same_layout = unsafe {
        class_getInstanceSize(std::ptr::from_ref(class!(NSPanel)).cast())
            == class_getInstanceSize(std::ptr::from_ref(class!(NSWindow)).cast())
    };
    if !same_layout {
        return false;
    }
    // SAFETY: it was checked above that NSPanel does not go beyond NSWindow's area. The added class
    // has no data and only overrides one method
    unsafe {
        object_setClass(window.cast(), std::ptr::from_ref(panel_class()).cast());
        let style: usize = msg_send![window, styleMask];
        let _: () = msg_send![window, setStyleMask: style | STYLE_NONACTIVATING_PANEL];
        let _: () = msg_send![window, setCollectionBehavior: COLLECTION_BEHAVIOR];
        let _: () = msg_send![window, setLevel: LEVEL];
        // By default a panel hides when the app becomes inactive. This app does not become active,
        // so it would disappear right after being shown
        let _: () = msg_send![window, setHidesOnDeactivate: false];
        round_corners(window);
    }
    true
}
/// Rounds the window's corners. The window itself is made transparent, and the content view is
/// clipped with a layer with rounded corners.
/// The shadow is made from the shape of the content, so it follows the rounded corners
///
/// # Safety
///
/// `window` is a live NSWindow, and this must be called from the main thread.
unsafe fn round_corners(window: *mut AnyObject) {
    // SAFETY: only sets properties of NSWindow / NSView / CALayer
    unsafe {
        let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![window, setOpaque: false];
        let _: () = msg_send![window, setBackgroundColor: clear];
        let content: *mut AnyObject = msg_send![window, contentView];
        if content.is_null() {
            return;
        }
        let _: () = msg_send![content, setWantsLayer: true];
        let layer: *mut AnyObject = msg_send![content, layer];
        if layer.is_null() {
            return;
        }
        let _: () = msg_send![layer, setCornerRadius: CORNER_RADIUS];
        let _: () = msg_send![layer, setMasksToBounds: true];
        let _: () = msg_send![window, setHasShadow: true];
    }
}

/// Shows the panel and makes it the destination of key input. Does not activate the app.
///
/// # Safety
///
/// `ns_window` is a live window that `convert` has turned into a panel (it returned `true`), and
/// this must be called from the main thread.
pub unsafe fn show(ns_window: *mut c_void) {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: NSApplication / NSWindow methods without arguments. `web_view_in` only reads the view
    // tree
    unsafe {
        // After the whole app was hidden with `hide`, the window does not show unless the app is
        // brought back
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let hidden: Bool = msg_send![app, isHidden];
        if hidden.as_bool() {
            let _: () = msg_send![app, unhideWithoutActivation];
        }
        let _: () = msg_send![window, orderFrontRegardless];
        // The shadow of a transparent window is made from the content at the time it is shown.
        // Without rebuilding it, a square shadow or no shadow remains
        let _: () = msg_send![window, invalidateShadow];
        hide_siri_input_windows();
        let _: () = msg_send![window, makeKeyWindow];
        // Even in the key window, key input does not reach the page unless the WebView is the first
        // responder
        let content: *mut AnyObject = msg_send![window, contentView];
        if let Some(web_view) = web_view_in(content) {
            let _: Bool = msg_send![window, makeFirstResponder: web_view];
        }
    }
}

/// Hides the panel. Key input goes back to the previous app.
///
/// When launched or shown again from the Finder or `open -a`, the app itself has become active, and
/// removing the panel does not return key input to the previous app. With `yield_to_previous_app`,
/// the whole app is hidden in that case to return it.
/// The app's other windows (settings) are hidden too, so pass false while one is open.
///
/// # Safety
///
/// `ns_window` is a live window that `convert` has turned into a panel (it returned `true`), and
/// this must be called from the main thread.
pub unsafe fn hide(ns_window: *mut c_void, yield_to_previous_app: bool) {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: NSWindow / NSApplication methods. sender may be nil
    unsafe {
        let _: () = msg_send![window, orderOut: std::ptr::null::<AnyObject>()];
        if !yield_to_previous_app {
            return;
        }
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let active: Bool = msg_send![app, isActive];
        if active.as_bool() {
            let _: () = msg_send![app, hide: std::ptr::null::<AnyObject>()];
        }
    }
}

/// Whether the panel is the key window.
///
/// # Safety
///
/// `ns_window` is a live window that `convert` has turned into a panel (it returned `true`), and
/// this must be called from the main thread.
pub unsafe fn is_key_window(ns_window: *mut c_void) -> bool {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: an NSWindow method without arguments
    let key: Bool = unsafe { msg_send![window, isKeyWindow] };
    key.as_bool()
}

/// Whether the panel is the key window and the WebView is the first responder. That is, whether key
/// input reaches the page.
///
/// # Safety
///
/// `ns_window` is a live window that `convert` has turned into a panel (it returned `true`), and
/// this must be called from the main thread.
pub unsafe fn receives_keys(ns_window: *mut c_void) -> bool {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: an NSWindow method without arguments. `web_view_in` only reads the view tree
    unsafe {
        if !is_key_window(ns_window) || siri_input_window_up() {
            return false;
        }
        let content: *mut AnyObject = msg_send![window, contentView];
        let Some(web_view) = web_view_in(content) else {
            return true;
        };
        let responder: *mut AnyObject = msg_send![window, firstResponder];
        if responder.is_null() {
            return false;
        }
        // WKWebView passes the first responder on to its own subviews, so a view inside it is fine
        let is_view: Bool = msg_send![responder, isKindOfClass: class!(NSView)];
        if !is_view.as_bool() {
            return false;
        }
        let inside: Bool = msg_send![responder, isDescendantOf: web_view];
        inside.as_bool()
    }
}

/// Whether Siri's input window is shown inside the app.
///
/// # Safety
///
/// Must be called from the main thread.
pub unsafe fn siri_input_window_up() -> bool {
    // SAFETY: guaranteed by the caller
    !unsafe { siri_input_windows() }.is_empty()
}

/// Siri's input window shown inside the app.
///
/// # Safety
///
/// Must be called from the main thread.
unsafe fn siri_input_windows() -> Vec<*mut AnyObject> {
    // SAFETY: calls NSApplication / NSWindow methods without arguments, on the main thread
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let windows: *mut AnyObject = msg_send![app, windows];
        let count: usize = msg_send![windows, count];
        (0..count)
            .map(|index| -> *mut AnyObject { msg_send![windows, objectAtIndex: index] })
            .filter(|&window| {
                let visible: Bool = msg_send![window, isVisible];
                visible.as_bool()
                    && (*window)
                        .class()
                        .name()
                        .to_string_lossy()
                        .contains(SIRI_INPUT_WINDOW)
            })
            .collect()
    }
}

/// Hides Siri's input window. It can already be shown at the time the panel is shown.
///
/// # Safety
///
/// Must be called from the main thread.
pub unsafe fn hide_siri_input_windows() {
    // SAFETY: guaranteed by the caller
    for window in unsafe { siri_input_windows() } {
        // SAFETY: a live NSWindow taken from the app's window list
        let _: () = unsafe { msg_send![window, orderOut: std::ptr::null::<AnyObject>()] };
    }
}

/// The first WKWebView found under `view`.
///
/// # Safety
///
/// `view` is null or a live NSView, and this must be called from the main thread.
unsafe fn web_view_in(view: *mut AnyObject) -> Option<*mut AnyObject> {
    if view.is_null() {
        return None;
    }
    let class = AnyClass::get(c"WKWebView")?;
    // SAFETY: NSView methods. The subviews array is only read while it is alive
    unsafe {
        let matches: Bool = msg_send![view, isKindOfClass: class];
        if matches.as_bool() {
            return Some(view);
        }
        let subviews: *mut AnyObject = msg_send![view, subviews];
        let count: usize = msg_send![subviews, count];
        (0..count).find_map(|index| {
            let child: *mut AnyObject = msg_send![subviews, objectAtIndex: index];
            web_view_in(child)
        })
    }
}
