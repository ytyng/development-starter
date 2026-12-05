//! macOS: メインウインドウを、アプリをアクティブにせずにキー入力を受け取るパネルにする。
//!
//! 通常のウインドウは、キー入力を受け取るためにアプリをアクティブにする必要があり、他のアプリが
//! フルスクリーンだと Space が切り替わる。nonactivating の NSPanel はアプリをアクティブにせずに
//! キー入力を受け取れ、フルスクリーンのアプリの上にも出せる。隠せばキー入力は元のアプリへ戻る。
//!
//! Tauri は NSPanel を作れないので、作られた NSWindow のクラスを実行時に差し替える。

use objc2::ffi::{class_getInstanceSize, object_setClass};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use std::ffi::c_void;
use std::sync::OnceLock;

/// NSWindowStyleMaskNonactivatingPanel
const STYLE_NONACTIVATING_PANEL: usize = 1 << 7;
/// すべての Space に出す | Mission Control で動かさない | フルスクリーンのアプリの上に出す
const COLLECTION_BEHAVIOR: usize = (1 << 0) | (1 << 4) | (1 << 8);
/// メニューバーの 1 つ上 (`NSMainMenuWindowLevel + 1`)。Dock とフルスクリーンのウインドウより手前
const LEVEL: isize = 25;

/// 角の丸みの半径 (point)。タイトルバーの無いウインドウは角が四角いので、中身を丸く切り抜く
const CORNER_RADIUS: f64 = 12.0;
/// macOS 27 がアプリ内に出す Siri の入力ウインドウ (入力欄の横に Siri のマークが出る) のクラス名の一部。
/// これがキーウインドウの間は、パネルが自分をキーウインドウだと答えていてもキー入力はすべてそちらへ行く
const SIRI_INPUT_WINDOW: &str = "CampoLightweightUIHost";

extern "C-unwind" fn can_become_key_window(_: &AnyObject, _: Sel) -> Bool {
    Bool::YES
}

/// キー入力を受け取れる NSPanel のサブクラス。タイトルバーの無いパネルは既定では受け取れないので、
/// ウインドウの見た目によらず受け取れるようにしておく
fn panel_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"DevelopmentStarterPanel", class!(NSPanel))
            .expect("the class name is not taken");
        // SAFETY: `canBecomeKeyWindow` は引数を取らず BOOL を返し、関数の型と一致する
        unsafe {
            builder.add_method(
                sel!(canBecomeKeyWindow),
                can_become_key_window as extern "C-unwind" fn(_, _) -> _,
            );
        }
        builder.register()
    })
}

/// ウインドウをパネルにする。できたら `true`。
///
/// # Safety
///
/// `ns_window` は生きている NSWindow で、メインスレッドから呼ぶこと。
pub unsafe fn convert(ns_window: *mut c_void) -> bool {
    let window = ns_window.cast::<AnyObject>();
    // ウインドウの実体は tao の TaoWindow で、NSWindow の後ろに tao のデータ (`focusable`) を足したもの。
    // NSPanel が NSWindow より大きいと、差し替えた後に NSPanel がそのデータの領域を自分のものとして使ってしまう。
    // 差し替えると TaoWindow のメソッド (`canBecomeKeyWindow` / `canBecomeMainWindow` / `sendEvent:`) は呼ばれなくなり、
    // `focusable` もクラスから引けなくなる。tao の `set_focusable` (Tauri の `set_focusable`) は名前でこれを引くので、
    // 差し替えた後に呼ぶと落ちる。このアプリは呼んでいない
    // SAFETY: どちらも登録済みのクラス
    let same_layout = unsafe {
        class_getInstanceSize(std::ptr::from_ref(class!(NSPanel)).cast())
            == class_getInstanceSize(std::ptr::from_ref(class!(NSWindow)).cast())
    };
    if !same_layout {
        return false;
    }
    // SAFETY: NSPanel が NSWindow の領域からはみ出さないことは上で確かめた。足したクラスはデータを持たず、メソッドを 1 つ上書きするだけ
    unsafe {
        object_setClass(window.cast(), std::ptr::from_ref(panel_class()).cast());
        let style: usize = msg_send![window, styleMask];
        let _: () = msg_send![window, setStyleMask: style | STYLE_NONACTIVATING_PANEL];
        let _: () = msg_send![window, setCollectionBehavior: COLLECTION_BEHAVIOR];
        let _: () = msg_send![window, setLevel: LEVEL];
        // パネルは既定ではアプリが非アクティブになると隠れる。このアプリはアクティブにならないので、出した直後に消えてしまう
        let _: () = msg_send![window, setHidesOnDeactivate: false];
        round_corners(window);
    }
    true
}
/// ウインドウの角を丸くする。ウインドウ自体は透明にして、中身のビューを角の丸いレイヤーで切り抜く。
/// 影は中身の形から作られるので、丸い角に沿う
///
/// # Safety
///
/// `window` は生きている NSWindow で、メインスレッドから呼ぶこと。
unsafe fn round_corners(window: *mut AnyObject) {
    // SAFETY: NSWindow / NSView / CALayer のプロパティを設定するだけ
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

/// パネルを表示して、キー入力の宛先にする。アプリはアクティブにしない。
///
/// # Safety
///
/// `ns_window` は `convert` 済みの生きているウインドウで、メインスレッドから呼ぶこと。
pub unsafe fn show(ns_window: *mut c_void) {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: 引数の無い NSApplication / NSWindow のメソッド。`web_view_in` はビューの木を読むだけ
    unsafe {
        // `hide` でアプリごと隠した後は、アプリを戻さないとウインドウが出ない
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let hidden: Bool = msg_send![app, isHidden];
        if hidden.as_bool() {
            let _: () = msg_send![app, unhideWithoutActivation];
        }
        let _: () = msg_send![window, orderFrontRegardless];
        // 透明なウインドウの影は表示時の中身から作られる。作り直さないと四角い影や影の無い状態が残る
        let _: () = msg_send![window, invalidateShadow];
        hide_siri_input_windows();
        let _: () = msg_send![window, makeKeyWindow];
        // キーウインドウでも first responder が WebView でなければ、キー入力はページに届かない
        let content: *mut AnyObject = msg_send![window, contentView];
        if let Some(web_view) = web_view_in(content) {
            let _: Bool = msg_send![window, makeFirstResponder: web_view];
        }
    }
}

/// パネルを隠す。キー入力は前のアプリへ戻る。
///
/// Finder や `open -a` から起動・再表示された時はアプリ自体がアクティブになっていて、パネルを消しても
/// キー入力が前のアプリへ戻らない。`yield_to_previous_app` なら、その時にアプリごと隠して返す。
/// アプリの他のウインドウ (設定) も一緒に隠れるので、それが開いている時は false にすること。
///
/// # Safety
///
/// `ns_window` は `convert` 済みの生きているウインドウで、メインスレッドから呼ぶこと。
pub unsafe fn hide(ns_window: *mut c_void, yield_to_previous_app: bool) {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: NSWindow / NSApplication のメソッド。sender は nil でよい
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

/// パネルがキーウインドウか。
///
/// # Safety
///
/// `ns_window` は `convert` 済みの生きているウインドウで、メインスレッドから呼ぶこと。
pub unsafe fn is_key_window(ns_window: *mut c_void) -> bool {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: 引数の無い NSWindow のメソッド
    let key: Bool = unsafe { msg_send![window, isKeyWindow] };
    key.as_bool()
}

/// パネルがキーウインドウで、WebView が first responder か。つまりキー入力がページに届くか。
///
/// # Safety
///
/// `ns_window` は `convert` 済みの生きているウインドウで、メインスレッドから呼ぶこと。
pub unsafe fn receives_keys(ns_window: *mut c_void) -> bool {
    let window = ns_window.cast::<AnyObject>();
    // SAFETY: 引数の無い NSWindow のメソッド。`web_view_in` はビューの木を読むだけ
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
        // WKWebView は first responder を自分の子ビューへ渡すので、中のビューならよい
        let is_view: Bool = msg_send![responder, isKindOfClass: class!(NSView)];
        if !is_view.as_bool() {
            return false;
        }
        let inside: Bool = msg_send![responder, isDescendantOf: web_view];
        inside.as_bool()
    }
}

/// Siri の入力ウインドウがアプリ内に出ているか。
///
/// # Safety
///
/// メインスレッドから呼ぶこと。
pub unsafe fn siri_input_window_up() -> bool {
    // SAFETY: 呼び出し側の保証
    !unsafe { siri_input_windows() }.is_empty()
}

/// アプリ内に出ている Siri の入力ウインドウ。
///
/// # Safety
///
/// メインスレッドから呼ぶこと。
unsafe fn siri_input_windows() -> Vec<*mut AnyObject> {
    // SAFETY: 引数の無い NSApplication / NSWindow のメソッドを、メインスレッドで呼ぶ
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

/// Siri の入力ウインドウを隠す。パネルを表示する時点で既に出ていることがある。
///
/// # Safety
///
/// メインスレッドから呼ぶこと。
pub unsafe fn hide_siri_input_windows() {
    // SAFETY: 呼び出し側の保証
    for window in unsafe { siri_input_windows() } {
        // SAFETY: アプリのウインドウ一覧から取った生きている NSWindow
        let _: () = unsafe { msg_send![window, orderOut: std::ptr::null::<AnyObject>()] };
    }
}

/// `view` 以下で最初に見つかる WKWebView。
///
/// # Safety
///
/// `view` は null か生きている NSView で、メインスレッドから呼ぶこと。
unsafe fn web_view_in(view: *mut AnyObject) -> Option<*mut AnyObject> {
    if view.is_null() {
        return None;
    }
    let class = AnyClass::get(c"WKWebView")?;
    // SAFETY: NSView のメソッド。subviews の配列は生きている間に読むだけ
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
