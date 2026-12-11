//! Thin AppKit glue, written with raw `objc2::msg_send!` so it doesn't depend on
//! any particular version of the generated AppKit bindings.
//!
//! Everything in here must be called on the main thread (the tao event loop
//! callback runs there).

use std::ffi::{CStr, CString, c_void};

use block2::RcBlock;
use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, sel};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// AppKit rectangle: origin is the bottom-left corner, y grows upwards, and the
/// global origin is the bottom-left corner of the primary screen.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for Rect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[Point::ENCODING, Size::ENCODING]);
}

impl Rect {
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect { origin: Point { x, y }, size: Size { width: w, height: h } }
    }
    pub fn min_x(&self) -> f64 {
        self.origin.x
    }
    pub fn min_y(&self) -> f64 {
        self.origin.y
    }
    pub fn max_x(&self) -> f64 {
        self.origin.x + self.size.width
    }
    pub fn max_y(&self) -> f64 {
        self.origin.y + self.size.height
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min_x() && p.x < self.max_x() && p.y >= self.min_y() && p.y < self.max_y()
    }
    pub fn inset(&self, dx: f64, dy: f64) -> Rect {
        Rect::new(self.origin.x + dx, self.origin.y + dy, self.size.width - 2.0 * dx, self.size.height - 2.0 * dy)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    /// Whole display.
    pub frame: Rect,
    /// Display minus menu bar and Dock.
    pub visible: Rect,
}

type Id = *mut AnyObject;

fn nil() -> Id {
    std::ptr::null_mut()
}

fn ns_string(s: &str) -> Id {
    let c = CString::new(s).unwrap_or_default();
    unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
}

fn ns_app() -> Id {
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

/// Make a tao window behave like a floating side panel: above normal windows,
/// present on every Space (including other apps' full-screen Spaces), not part
/// of Cmd-` cycling / Exposé, no native shadow (the web content draws its own).
pub fn configure_floating_window(ns_window: *mut c_void) {
    let w = ns_window as Id;
    if w.is_null() {
        return;
    }
    const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
    const STATIONARY: usize = 1 << 4;
    const IGNORES_CYCLE: usize = 1 << 6;
    const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
    const FLOATING_WINDOW_LEVEL: isize = 3;
    const ANIMATION_BEHAVIOR_NONE: isize = 2;
    unsafe {
        let _: () = msg_send![w, setLevel: FLOATING_WINDOW_LEVEL];
        let _: () = msg_send![
            w,
            setCollectionBehavior: CAN_JOIN_ALL_SPACES | STATIONARY | IGNORES_CYCLE | FULL_SCREEN_AUXILIARY
        ];
        let _: () = msg_send![w, setHasShadow: false];
        let _: () = msg_send![w, setOpaque: false];
        let clear: Id = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![w, setBackgroundColor: clear];
        let _: () = msg_send![w, setHidesOnDeactivate: false];
        let _: () = msg_send![w, setCanHide: false];
        let _: () = msg_send![w, setAnimationBehavior: ANIMATION_BEHAVIOR_NONE];
        let _: () = msg_send![w, setMovable: false];
    }
}

pub fn set_frame(ns_window: *mut c_void, frame: Rect) {
    let w = ns_window as Id;
    unsafe {
        let _: () = msg_send![w, setFrame: frame, display: true];
    }
}

pub fn set_alpha(ns_window: *mut c_void, alpha: f64) {
    let w = ns_window as Id;
    unsafe {
        let _: () = msg_send![w, setAlphaValue: alpha];
    }
}

/// Animate the window's frame and alpha together with Core Animation timing.
pub fn animate(ns_window: *mut c_void, frame: Rect, alpha: f64, duration: f64, ease_out: bool) {
    let w = ns_window as Id;
    unsafe {
        let ctx_cls = class!(NSAnimationContext);
        let _: () = msg_send![ctx_cls, beginGrouping];
        let ctx: Id = msg_send![ctx_cls, currentContext];
        let _: () = msg_send![ctx, setDuration: duration];
        if let Some(tf_cls) = objc2::runtime::AnyClass::get(c"CAMediaTimingFunction") {
            let name = ns_string(if ease_out { "easeOut" } else { "easeIn" });
            let tf: Id = msg_send![tf_cls, functionWithName: name];
            if !tf.is_null() {
                let _: () = msg_send![ctx, setTimingFunction: tf];
            }
        }
        let animator: Id = msg_send![w, animator];
        let _: () = msg_send![animator, setFrame: frame, display: true];
        let _: () = msg_send![animator, setAlphaValue: alpha];
        let _: () = msg_send![ctx_cls, endGrouping];
    }
}

pub fn order_front(ns_window: *mut c_void) {
    let w = ns_window as Id;
    unsafe {
        let _: () = msg_send![w, orderFrontRegardless];
    }
}

pub fn order_out(ns_window: *mut c_void) {
    let w = ns_window as Id;
    unsafe {
        let _: () = msg_send![w, orderOut: nil()];
    }
}

pub fn is_visible(ns_window: *mut c_void) -> bool {
    let w = ns_window as Id;
    unsafe { msg_send![w, isVisible] }
}

pub fn make_key(ns_window: *mut c_void) {
    let w = ns_window as Id;
    unsafe {
        let _: () = msg_send![w, makeKeyAndOrderFront: nil()];
    }
}

pub fn is_key(ns_window: *mut c_void) -> bool {
    let w = ns_window as Id;
    unsafe { msg_send![w, isKeyWindow] }
}

// ---------------------------------------------------------------------------
// Screens & mouse
// ---------------------------------------------------------------------------

pub fn mouse_location() -> Point {
    unsafe { msg_send![class!(NSEvent), mouseLocation] }
}

pub fn screens() -> Vec<Screen> {
    let mut out = Vec::new();
    unsafe {
        let arr: Id = msg_send![class!(NSScreen), screens];
        if arr.is_null() {
            return out;
        }
        let n: usize = msg_send![arr, count];
        for i in 0..n {
            let s: Id = msg_send![arr, objectAtIndex: i];
            let frame: Rect = msg_send![s, frame];
            let visible: Rect = msg_send![s, visibleFrame];
            out.push(Screen { frame, visible });
        }
    }
    out
}

/// The display currently under the mouse pointer (falls back to the primary display).
pub fn screen_under_mouse() -> Option<Screen> {
    let p = mouse_location();
    let all = screens();
    all.iter()
        .find(|s| {
            // mouseLocation can sit exactly on the max edge, so be inclusive there.
            let f = s.frame;
            p.x >= f.min_x() && p.x <= f.max_x() && p.y >= f.min_y() && p.y <= f.max_y()
        })
        .copied()
        .or_else(|| all.first().copied())
}

// ---------------------------------------------------------------------------
// Folder picker
// ---------------------------------------------------------------------------

fn rust_string(ns: Id) -> Option<String> {
    if ns.is_null() {
        return None;
    }
    let ptr: *const std::os::raw::c_char = unsafe { msg_send![ns, UTF8String] };
    (!ptr.is_null()).then(|| unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned())
}

/// Let the user pick (or create) a folder. The panel isn't modal and sits
/// above the floating panel; `on_done` gets the path, or None if cancelled.
pub fn choose_folder(message: &str, start: Option<&str>, on_done: impl Fn(Option<String>) + 'static) {
    unsafe {
        let panel: Id = msg_send![class!(NSOpenPanel), openPanel];
        if panel.is_null() {
            on_done(None);
            return;
        }
        let _: () = msg_send![panel, setCanChooseFiles: false];
        let _: () = msg_send![panel, setCanChooseDirectories: true];
        let _: () = msg_send![panel, setCanCreateDirectories: true];
        let _: () = msg_send![panel, setAllowsMultipleSelection: false];
        let _: () = msg_send![panel, setMessage: ns_string(message)];
        if let Some(dir) = start.filter(|d| std::path::Path::new(d).is_dir()) {
            let url: Id = msg_send![class!(NSURL), fileURLWithPath: ns_string(dir), isDirectory: true];
            let _: () = msg_send![panel, setDirectoryURL: url];
        }
        const MODAL_PANEL_LEVEL: isize = 8;
        let _: () = msg_send![panel, setLevel: MODAL_PANEL_LEVEL];
        let handler = RcBlock::new(move |response: isize| {
            const MODAL_RESPONSE_OK: isize = 1;
            let path = if response == MODAL_RESPONSE_OK {
                let url: Id = msg_send![panel, URL];
                if url.is_null() { None } else { rust_string(msg_send![url, path]) }
            } else {
                None
            };
            on_done(path);
        });
        let _: () = msg_send![panel, beginWithCompletionHandler: &*handler];
    }
}

// ---------------------------------------------------------------------------
// Scrolling over other apps
// ---------------------------------------------------------------------------

/// One trackpad (or Magic Mouse) scroll event, as the fingers moved.
#[derive(Clone, Copy, Debug)]
pub struct Scroll {
    /// Finger movement in points: + is right / down, whatever the "natural
    /// scrolling" setting.
    pub dx: f64,
    pub dy: f64,
    /// The fingers just touched down: a new gesture.
    pub began: bool,
    /// Coasting after the fingers lifted.
    pub momentum: bool,
    /// Seconds since boot.
    pub time: f64,
}

/// Watch scroll events going to other apps. This only observes (the events
/// still reach their app) and, unlike watching keys, needs no Accessibility
/// permission. Events without precise deltas (classic mouse wheels) are
/// skipped. The monitor lasts as long as the returned object is kept.
pub fn monitor_scroll(on_scroll: impl Fn(Scroll) + 'static) -> Option<Retained<AnyObject>> {
    const MASK_SCROLL_WHEEL: u64 = 1 << 22;
    const PHASE_BEGAN: usize = 1;
    let handler = RcBlock::new(move |event: *mut AnyObject| {
        if event.is_null() {
            return;
        }
        unsafe {
            let precise: bool = msg_send![event, hasPreciseScrollingDeltas];
            if !precise {
                return;
            }
            let dx: f64 = msg_send![event, scrollingDeltaX];
            let dy: f64 = msg_send![event, scrollingDeltaY];
            let inverted: bool = msg_send![event, isDirectionInvertedFromDevice];
            let phase: usize = msg_send![event, phase];
            let momentum: usize = msg_send![event, momentumPhase];
            let time: f64 = msg_send![event, timestamp];
            // The deltas say where the content goes; with natural scrolling
            // ("inverted") that is where the fingers go.
            let sign = if inverted { 1.0 } else { -1.0 };
            on_scroll(Scroll {
                dx: dx * sign,
                dy: dy * sign,
                began: phase & PHASE_BEGAN != 0,
                momentum: momentum != 0,
                time,
            });
        }
    });
    unsafe { msg_send![class!(NSEvent), addGlobalMonitorForEventsMatchingMask: MASK_SCROLL_WHEEL, handler: &*handler] }
}

// ---------------------------------------------------------------------------
// Application activation
// ---------------------------------------------------------------------------

pub fn app_is_active() -> bool {
    unsafe { msg_send![ns_app(), isActive] }
}

pub fn activate_app() {
    unsafe {
        let app = ns_app();
        let modern: bool = msg_send![app, respondsToSelector: sel!(activate)];
        if modern {
            let _: () = msg_send![app, activate];
        } else {
            let _: () = msg_send![app, activateIgnoringOtherApps: true];
        }
    }
}

/// A handle to another running application, used to give focus back to
/// whatever the user was working in before they summoned the panel.
pub struct RunningApp(Retained<AnyObject>);

pub fn frontmost_other_app() -> Option<RunningApp> {
    unsafe {
        let ws: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Option<Retained<AnyObject>> = msg_send![ws, frontmostApplication];
        let app = app?;
        let pid: i32 = msg_send![&*app, processIdentifier];
        if pid == std::process::id() as i32 {
            return None;
        }
        Some(RunningApp(app))
    }
}

impl RunningApp {
    pub fn activate(&self) {
        unsafe {
            let terminated: bool = msg_send![&*self.0, isTerminated];
            if terminated {
                return;
            }
            let app = ns_app();
            let can_yield: bool = msg_send![app, respondsToSelector: sel!(yieldActivationToApplication:)];
            if can_yield {
                let _: () = msg_send![app, yieldActivationToApplication: &*self.0];
            }
            let _: bool = msg_send![&*self.0, activateWithOptions: 0usize];
        }
    }
}
