//! FloatNotes — a floating side-panel notes app for macOS.
//!
//! Architecture
//! - Rust owns everything native: two borderless, transparent, always-on-top
//!   windows (the panel and the small pull tab shown while it is hidden), the
//!   slide in/out animation, hover-to-reveal, the global shortcut, the menu-bar
//!   icon, persistence and single-instance handling.
//! - The panel's UI is HTML/CSS/JS rendered by the system WKWebView (via wry),
//!   served from the binary through the `floatnotes://` scheme.
//! - The two halves talk through `window.ipc.postMessage` (JS -> Rust) and
//!   `FN.receive(...)` (Rust -> JS).

mod native;
mod storage;
mod sync;
mod tray;

use std::borrow::Cow;
use std::collections::HashSet;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use base64::Engine;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde_json::{Value, json};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS, WindowExtMacOS};
use tao::window::{Window, WindowBuilder};
use tray_icon::menu::MenuEvent;
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use wry::http::{Request, Response, StatusCode, header::CONTENT_TYPE};
use wry::{WebView, WebViewBuilder};

use native::{Point, Rect, Screen};
use storage::{Settings, Storage};
use sync::SyncError;

// Layout constants shared with ui/style.css (--pad, --grip).
/// Transparent margin around the cards so the CSS shadows aren't clipped.
const PAD: f64 = 16.0;
/// Column beside the cards that holds the resize / hide grip.
const GRIP: f64 = 18.0;
/// Gap between the cards and the edge of the usable screen area.
const EDGE: f64 = 12.0;
const HANDLE_W: f64 = 14.0;
const HANDLE_H: f64 = 88.0;

const SHOW_SECS: f64 = 0.26;
const HIDE_SECS: f64 = 0.20;
/// How long the pointer must rest on the screen edge before the panel slides in.
const HOVER_DWELL: Duration = Duration::from_millis(220);
/// How long the pointer may wander off a hover-opened panel before it slides away.
const LEAVE_GRACE: Duration = Duration::from_millis(500);

const SCHEME: &str = "floatnotes";

const SYNC_STATE: &str = "sync-state.json";
/// The last document both sides agreed on; lets the merge tell real conflicts
/// (both sides edited the same note) from one-sided edits.
const SYNC_BASE: &str = "sync-base.json";
/// Note files last read from / written to the bucket, so unchanged ones aren't downloaded again.
const SYNC_CACHE: &str = "sync-cache.json";
/// Quiet time after an edit before syncing it.
const SYNC_AFTER_EDIT: Duration = Duration::from_secs(8);

enum UserEvent {
    Ipc(String),
    HandleIpc(String),
    Menu(MenuEvent),
    Tray(TrayIconEvent),
    HotKey(GlobalHotKeyEvent),
    /// Another launch of the app asked us to show the panel.
    External(String),
    SyncFetched {
        token: u64,
        result: Result<sync::Remote, SyncError>,
        cache: sync::Cache,
    },
    SyncPushed {
        token: u64,
        result: Result<sync::Pushed, SyncError>,
        cache: sync::Cache,
    },
    SyncTested(Result<bool, SyncError>),
}

#[derive(Default)]
struct Syncer {
    busy: bool,
    /// Another sync was requested while one was running.
    pending: bool,
    due: Option<Instant>,
    next_periodic: Option<Instant>,
    token: u64,
    retries: u8,
    /// What the last fetch found in the bucket; consumed by the push.
    remote: Option<sync::Remote>,
    cache: sync::Cache,
    /// Waiting for the UI to merge (it answers with "syncMerged").
    merge_deadline: Option<Instant>,
    /// Document being pushed; becomes the new sync base once it's stored.
    merged: Option<Value>,
    state: sync::State,
    /// "idle" | "syncing" | "ok" | "error"
    status: &'static str,
    error: Option<(String, String)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Reveal {
    /// Hotkey, tray, pull tab click: slide in and take keyboard focus.
    Focus,
    /// Pointer rested on the screen edge: slide in without stealing focus.
    Hover,
}

struct App {
    storage: Storage,
    settings: Settings,
    panel: Window,
    panel_view: WebView,
    handle: Window,
    _handle_view: WebView,
    hotkeys: GlobalHotKeyManager,
    hotkey: Option<HotKey>,
    hotkey_error: Option<Value>,
    tray: Option<tray::Tray>,
    proxy: EventLoopProxy<UserEvent>,
    syncer: Syncer,
    /// Cached so the Keychain is read once per launch, not on every sync.
    secret: Option<String>,
    _app_menu: Option<tray_icon::menu::Menu>,

    screen: Screen,
    shown: bool,
    ui_ready: bool,
    show_when_ready: bool,
    opened_by_hover: bool,
    prev_app: Option<native::RunningApp>,
    hover_since: Option<Instant>,
    leave_since: Option<Instant>,
    order_out_at: Option<Instant>,
    last_hide: Instant,
    last_screen_check: Instant,
    quit_deadline: Option<Instant>,
    exit: bool,
}

impl App {
    fn panel_ns(&self) -> *mut std::ffi::c_void {
        self.panel.ns_window()
    }

    fn handle_ns(&self) -> *mut std::ffi::c_void {
        self.handle.ns_window()
    }

    // ---------------------------------------------------------------- geometry

    /// (on-screen frame, off-screen frame) of the panel window on `self.screen`.
    fn panel_frames(&self) -> (Rect, Rect) {
        let vf = self.screen.visible;
        let sf = self.screen.frame;
        let w = self.settings.width + GRIP + 2.0 * PAD;
        let h = vf.size.height - 2.0 * EDGE + 2.0 * PAD;
        let y = vf.min_y() + EDGE - PAD;
        if self.settings.left() {
            let shown = Rect::new(vf.min_x() + EDGE - PAD, y, w, h);
            let hidden = Rect::new(sf.min_x() - w + PAD, y, w, h);
            (shown, hidden)
        } else {
            let shown = Rect::new(vf.max_x() - EDGE + PAD - w, y, w, h);
            let hidden = Rect::new(sf.max_x() - PAD, y, w, h);
            (shown, hidden)
        }
    }

    fn handle_frame(&self) -> Rect {
        let vf = self.screen.visible;
        let travel = (vf.size.height - HANDLE_H - 2.0 * EDGE).max(0.0);
        let y = vf.min_y() + EDGE + travel * self.settings.handle_position;
        let x = if self.settings.left() { vf.min_x() } else { vf.max_x() - HANDLE_W };
        Rect::new(x, y, HANDLE_W, HANDLE_H)
    }

    /// Where resting the pointer reveals the panel: the outermost pixel column of
    /// the screen along the panel's height, plus the pull tab itself.
    fn in_reveal_zone(&self, p: Point) -> bool {
        let sf = self.screen.frame;
        let vf = self.screen.visible;
        let on_edge = if self.settings.left() { p.x <= sf.min_x() + 1.0 } else { p.x >= sf.max_x() - 1.0 };
        let in_band = p.y >= vf.min_y() + EDGE && p.y <= vf.max_y() - EDGE;
        let on_tab = self.settings.show_handle && self.handle_frame().inset(-2.0, -2.0).contains(p);
        (on_edge && in_band) || on_tab
    }

    fn refresh_screen(&mut self) {
        let all = native::screens();
        let current = all.iter().find(|s| s.frame == self.screen.frame).or_else(|| all.first()).copied();
        if let Some(s) = current
            && s != self.screen
        {
            self.screen = s;
            if self.shown {
                native::set_frame(self.panel_ns(), self.panel_frames().0);
            }
            self.update_handle();
        }
    }

    // ---------------------------------------------------------------- show / hide

    fn show(&mut self, how: Reveal) {
        let focus = how == Reveal::Focus;
        if self.shown {
            if focus {
                self.opened_by_hover = false;
                self.focus_panel();
            }
            return;
        }
        // Hotkey / menu-bar: follow the pointer to whichever display it's on.
        // Hover: the pointer is already on our screen's edge.
        if focus {
            if let Some(s) = native::screen_under_mouse() {
                self.screen = s;
            }
        } else {
            self.refresh_screen();
        }
        if !native::app_is_active() {
            // Remember who had the keyboard so hiding can hand it back, even if
            // the panel was opened by hover and only clicked into later.
            self.prev_app = native::frontmost_other_app();
        }
        self.shown = true;
        self.opened_by_hover = !focus;
        self.hover_since = None;
        self.leave_since = None;
        self.order_out_at = None;

        let (on, off) = self.panel_frames();
        let win = self.panel_ns();
        if !native::is_visible(win) {
            native::set_alpha(win, 0.0);
            native::set_frame(win, off);
        }
        native::order_front(win);
        native::animate(win, on, 1.0, SHOW_SECS, true);
        native::order_out(self.handle_ns());
        if focus {
            self.focus_panel();
        }
        self.emit(json!({ "type": "shown", "focused": focus }));
    }

    fn focus_panel(&mut self) {
        if !native::app_is_active() && self.prev_app.is_none() {
            self.prev_app = native::frontmost_other_app();
        }
        native::activate_app();
        native::make_key(self.panel_ns());
    }

    fn hide(&mut self) {
        if !self.shown {
            return;
        }
        self.shown = false;
        self.opened_by_hover = false;
        self.leave_since = None;
        self.last_hide = Instant::now();
        let win = self.panel_ns();
        let had_focus = native::is_key(win) && native::app_is_active();
        native::animate(win, self.panel_frames().1, 0.0, HIDE_SECS, false);
        self.order_out_at = Some(Instant::now() + Duration::from_secs_f64(HIDE_SECS + 0.04));
        // Hand the keyboard back to whatever the user was doing before.
        let prev = self.prev_app.take();
        if had_focus && let Some(app) = prev {
            app.activate();
        }
        self.emit(json!({ "type": "hidden" }));
    }

    fn toggle(&mut self) {
        if self.shown && native::is_key(self.panel_ns()) && native::app_is_active() {
            self.hide();
        } else {
            self.show(Reveal::Focus);
        }
    }

    fn update_handle(&self) {
        let h = self.handle_ns();
        if !self.shown && self.order_out_at.is_none() && self.settings.show_handle && self.ui_ready {
            native::set_frame(h, self.handle_frame());
            native::order_front(h);
        } else {
            native::order_out(h);
        }
    }

    // ---------------------------------------------------------------- timers

    fn tick(&mut self) {
        let now = Instant::now();

        if self.order_out_at.is_some_and(|t| now >= t) {
            self.order_out_at = None;
            if !self.shown {
                native::order_out(self.panel_ns());
            }
            self.update_handle();
        }

        if self.quit_deadline.is_some_and(|t| now >= t) {
            self.exit = true;
        }

        if self.syncer.merge_deadline.is_some_and(|t| now >= t) {
            self.finish_sync(Err(SyncError::Local("the panel didn't answer".into())));
        }
        if self.syncer.due.is_some_and(|t| now >= t) && !self.syncer.busy {
            self.start_sync();
        }
        if self.settings.sync.enabled && !self.syncer.busy && self.syncer.next_periodic.is_some_and(|t| now >= t) {
            self.syncer.next_periodic = None;
            self.start_sync();
        }

        if now.duration_since(self.last_screen_check) > Duration::from_secs(2) {
            self.last_screen_check = now;
            self.refresh_screen();
        }

        if !self.ui_ready {
            return;
        }

        if !self.shown {
            if self.settings.reveal_on_hover && self.in_reveal_zone(native::mouse_location()) {
                let since = *self.hover_since.get_or_insert(now);
                if now.duration_since(since) >= HOVER_DWELL {
                    self.show(Reveal::Hover);
                }
            } else {
                self.hover_since = None;
            }
        } else if self.opened_by_hover && !native::is_key(self.panel_ns()) {
            let zone = self.panel_frames().0.inset(-8.0, -8.0);
            if zone.contains(native::mouse_location()) {
                self.leave_since = None;
            } else {
                let since = *self.leave_since.get_or_insert(now);
                if now.duration_since(since) >= LEAVE_GRACE {
                    self.hide();
                }
            }
        }
    }

    fn control_flow(&self) -> ControlFlow {
        if self.exit {
            return ControlFlow::Exit;
        }
        let now = Instant::now();
        let mut next = now + Duration::from_secs(2);
        let mut consider = |t: Instant| next = next.min(t);
        if let Some(t) = self.order_out_at {
            consider(t);
        }
        for t in [self.quit_deadline, self.syncer.merge_deadline, self.syncer.due, self.syncer.next_periodic]
            .into_iter()
            .flatten()
        {
            consider(t);
        }
        let watching_edge = !self.shown && self.settings.reveal_on_hover;
        let watching_leave = self.shown && self.opened_by_hover;
        if watching_leave || self.hover_since.is_some() {
            consider(now + Duration::from_millis(40));
        } else if watching_edge {
            consider(now + Duration::from_millis(90));
        }
        ControlFlow::WaitUntil(next)
    }

    // ---------------------------------------------------------------- JS bridge

    fn emit(&self, msg: Value) {
        let js = format!("window.FN&&FN.receive({msg})");
        if let Err(err) = self.panel_view.evaluate_script(&js) {
            eprintln!("floatnotes: evaluate_script failed: {err}");
        }
    }

    fn emit_settings(&self, error: Option<Value>) {
        self.emit(json!({
            "type": "settings",
            "settings": self.settings,
            "secretSaved": self.secret.is_some(),
            "error": error,
        }));
    }

    fn emit_error(&self, code: &str, detail: impl ToString) {
        self.emit(json!({ "type": "error", "code": code, "detail": detail.to_string() }));
    }

    // ---------------------------------------------------------------- sync

    fn sync_status_json(&self) -> Value {
        json!({
            "type": "syncStatus",
            "state": self.syncer.status,
            "lastSync": self.syncer.state.last_sync,
            "code": self.syncer.error.as_ref().map(|e| e.0.clone()),
            "detail": self.syncer.error.as_ref().map(|e| e.1.clone()),
        })
    }

    fn request_sync(&mut self, delay: Duration) {
        if self.settings.sync.enabled && self.ui_ready {
            self.syncer.due = Some(Instant::now() + delay);
        }
    }

    fn start_sync(&mut self) {
        self.syncer.due = None;
        if !self.settings.sync.enabled {
            return;
        }
        if self.syncer.busy {
            self.syncer.pending = true;
            return;
        }
        let target = match sync::Target::from_settings(&self.settings.sync, self.secret.clone()) {
            Ok(t) => t,
            Err(err) => return self.finish_sync(Err(err)),
        };
        if self.syncer.state.target != target.id() {
            // A different bucket / prefix / account: start from scratch.
            self.syncer.state = sync::State { target: target.id(), ..Default::default() };
            self.syncer.cache = sync::Cache::default();
            self.storage.remove(SYNC_BASE);
            self.storage.remove(SYNC_CACHE);
            let _ = self.storage.save_json(SYNC_STATE, &self.syncer.state);
        }
        self.syncer.busy = true;
        self.syncer.token += 1;
        self.syncer.status = "syncing";
        self.emit(self.sync_status_json());
        let token = self.syncer.token;
        let proxy = self.proxy.clone();
        let mut cache = self.syncer.cache.clone();
        std::thread::spawn(move || {
            let result = sync::fetch(&sync::Client::new(target), &mut cache);
            let _ = proxy.send_event(UserEvent::SyncFetched { token, result, cache });
        });
    }

    fn keep_cache(&mut self, cache: sync::Cache) {
        self.syncer.cache = cache;
        let _ = self.storage.save_json(SYNC_CACHE, &self.syncer.cache);
    }

    fn on_sync_fetched(&mut self, token: u64, result: Result<sync::Remote, SyncError>, cache: sync::Cache) {
        if token != self.syncer.token || !self.syncer.busy {
            return;
        }
        self.keep_cache(cache);
        match result {
            Err(err) => self.finish_sync(Err(err)),
            Ok(remote) => {
                self.syncer.merge_deadline = Some(Instant::now() + Duration::from_secs(20));
                let base = self.storage.load_json(SYNC_BASE).unwrap_or(Value::Null);
                self.emit(json!({ "type": "syncRemote", "token": token, "remote": remote.doc, "base": base }));
                self.syncer.remote = Some(remote);
            }
        }
    }

    /// The UI merged local + remote; store it and push it (and images) back.
    fn on_sync_merged(&mut self, msg: &Value) {
        if msg["token"].as_u64() != Some(self.syncer.token) || !self.syncer.busy {
            return;
        }
        self.syncer.merge_deadline = None;
        let data = msg["data"].clone();
        if !data.is_object() {
            return self.finish_sync(Err(SyncError::Local("merge produced no document".into())));
        }
        if let Err(err) = self.storage.save_notes(&data) {
            return self.finish_sync(Err(SyncError::Local(err.to_string())));
        }
        let target = match sync::Target::from_settings(&self.settings.sync, self.secret.clone()) {
            Ok(t) => t,
            Err(err) => return self.finish_sync(Err(err)),
        };
        let Some(remote) = self.syncer.remote.take() else {
            return self.finish_sync(Err(SyncError::Local("nothing was fetched".into())));
        };
        let uploaded: HashSet<String> = self.syncer.state.uploaded.iter().cloned().collect();
        let images_dir = self.storage.images_dir();
        self.syncer.merged = Some(data.clone());
        let token = self.syncer.token;
        let proxy = self.proxy.clone();
        let mut cache = self.syncer.cache.clone();
        std::thread::spawn(move || {
            let client = sync::Client::new(target);
            let result = sync::push(&client, &data, &remote, &mut cache, &images_dir, &uploaded);
            let _ = proxy.send_event(UserEvent::SyncPushed { token, result, cache });
        });
    }

    fn on_sync_pushed(&mut self, token: u64, result: Result<sync::Pushed, SyncError>, cache: sync::Cache) {
        if token != self.syncer.token || !self.syncer.busy {
            return;
        }
        self.keep_cache(cache);
        match result {
            Ok(pushed) => {
                if let Some(doc) = self.syncer.merged.take() {
                    let _ = self.storage.save_json(SYNC_BASE, &doc);
                }
                let st = &mut self.syncer.state;
                for name in pushed.uploaded {
                    if !st.uploaded.contains(&name) {
                        st.uploaded.push(name);
                    }
                }
                st.last_sync = Some(storage::unix_secs());
                let _ = self.storage.save_json(SYNC_STATE, &self.syncer.state);
                if !pushed.downloaded.is_empty() {
                    self.emit(json!({ "type": "imagesUpdated" }));
                }
                self.finish_sync(Ok(()));
            }
            Err(SyncError::Conflict) if self.syncer.retries < 3 => {
                // Someone else wrote in between: fetch, merge and try again.
                self.syncer.retries += 1;
                self.syncer.busy = false;
                self.start_sync();
            }
            Err(err) => self.finish_sync(Err(err)),
        }
    }

    fn finish_sync(&mut self, result: Result<(), SyncError>) {
        let s = &mut self.syncer;
        s.busy = false;
        s.retries = 0;
        s.merge_deadline = None;
        s.merged = None;
        s.remote = None;
        match result {
            Ok(()) => {
                s.status = "ok";
                s.error = None;
            }
            Err(err) => {
                eprintln!("floatnotes: sync failed: {err}");
                s.status = "error";
                s.error = Some((err.code().to_string(), err.detail()));
            }
        }
        let minutes = u64::from(self.settings.sync.interval_min);
        s.next_periodic = (minutes > 0).then(|| Instant::now() + Duration::from_secs(minutes * 60));
        if std::mem::take(&mut s.pending) {
            s.due = Some(Instant::now());
        }
        self.emit(self.sync_status_json());
    }

    fn test_sync(&mut self) {
        let target = match sync::Target::from_settings(&self.settings.sync, self.secret.clone()) {
            Ok(t) => t,
            Err(err) => return self.on_sync_tested(Err(err)),
        };
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result = sync::probe(&sync::Client::new(target));
            let _ = proxy.send_event(UserEvent::SyncTested(result));
        });
    }

    fn on_sync_tested(&self, result: Result<bool, SyncError>) {
        let msg = match result {
            Ok(found) => json!({ "type": "syncTest", "ok": true, "found": found }),
            Err(err) => json!({ "type": "syncTest", "ok": false, "code": err.code(), "detail": err.detail() }),
        };
        self.emit(msg);
    }

    fn on_ipc(&mut self, raw: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        let cmd = msg["cmd"].as_str().unwrap_or_default();
        match cmd {
            "ready" => {
                self.emit(json!({
                    "type": "init",
                    "data": self.storage.load_notes(),
                    "settings": self.settings,
                    "secretSaved": self.secret.is_some(),
                    "hotkeyError": self.hotkey_error,
                    "version": env!("CARGO_PKG_VERSION"),
                    "dataDir": self.storage.dir.to_string_lossy(),
                }));
                self.emit(self.sync_status_json());
                if !self.ui_ready {
                    self.ui_ready = true;
                    self.request_sync(Duration::from_secs(2));
                    if self.show_when_ready {
                        self.show(Reveal::Focus);
                    } else {
                        self.update_handle();
                    }
                }
            }
            "save" => {
                if let Err(err) = self.storage.save_notes(&msg["data"]) {
                    self.emit_error("saveFailed", err);
                }
                self.request_sync(SYNC_AFTER_EDIT);
            }
            "settings" => match serde_json::from_value::<Settings>(msg["settings"].clone()) {
                Ok(s) => self.apply_settings(s.sanitized()),
                Err(err) => self.emit_settings(Some(json!({ "code": "settingsInvalid", "detail": err.to_string() }))),
            },
            "setSecret" => {
                let secret = msg["secret"].as_str().unwrap_or_default().trim().to_string();
                match sync::store_secret(&secret) {
                    Ok(()) => {
                        self.secret = (!secret.is_empty()).then_some(secret);
                        self.emit_settings(None);
                        self.request_sync(Duration::from_millis(300));
                    }
                    Err(err) => self.emit_settings(Some(json!({ "code": "keychainFailed", "detail": err }))),
                }
            }
            "syncNow" => {
                if self.settings.sync.enabled {
                    self.start_sync();
                }
            }
            "syncTest" => self.test_sync(),
            "syncMerged" => self.on_sync_merged(&msg),
            "hide" => self.hide(),
            "resize" => {
                let width = msg["width"].as_f64().unwrap_or(self.settings.width);
                self.settings.width = width.clamp(Settings::MIN_WIDTH, Settings::MAX_WIDTH).round();
                if self.shown {
                    native::set_frame(self.panel_ns(), self.panel_frames().0);
                }
                if msg["done"].as_bool().unwrap_or(false) {
                    let _ = self.storage.save_settings(&self.settings);
                    self.emit_settings(None);
                }
            }
            "saveImage" => {
                let id = msg["id"].clone();
                let name = msg["name"].as_str().unwrap_or_default();
                let result = base64::engine::general_purpose::STANDARD
                    .decode(msg["data"].as_str().unwrap_or_default())
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| self.storage.save_image(name, &bytes).map_err(|e| e.to_string()));
                match result {
                    Ok(name) => self.emit(json!({ "type": "imageSaved", "id": id, "name": name })),
                    Err(err) => self.emit(json!({ "type": "imageSaved", "id": id, "error": err })),
                }
            }
            "openUrl" => {
                let url = msg["url"].as_str().unwrap_or_default();
                let lower = url.to_ascii_lowercase();
                if lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:") {
                    open_path_or_url(url);
                    if self.settings.hide_on_blur {
                        self.hide();
                    }
                }
            }
            "revealData" => open_path_or_url(&self.storage.dir.to_string_lossy()),
            "export" => {
                let files: Vec<(String, String, String)> = msg["files"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|f| {
                                let s = |k: &str| f[k].as_str().unwrap_or_default().to_string();
                                (s("folder"), s("title"), s("content"))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                match self.storage.export_markdown(&files) {
                    Ok(path) => {
                        open_path_or_url(&path.to_string_lossy());
                        self.emit(json!({ "type": "exported", "path": path.to_string_lossy() }));
                    }
                    Err(err) => self.emit_error("exportFailed", err),
                }
            }
            "quit" => self.exit = true,
            "log" => eprintln!("floatnotes[ui]: {}", msg["message"].as_str().unwrap_or_default()),
            _ => {}
        }
    }

    fn apply_settings(&mut self, mut new: Settings) {
        let mut error = None;

        if new.hotkey != self.settings.hotkey {
            match self.register_hotkey(&new.hotkey) {
                Ok(()) => self.hotkey_error = None,
                Err(err) => {
                    error =
                        Some(json!({ "code": "hotkeyUnavailable", "key": hotkey_symbols(&new.hotkey), "detail": err }));
                    let _ = self.register_hotkey(&self.settings.hotkey.clone());
                    new.hotkey = self.settings.hotkey.clone();
                }
            }
        }

        if new.launch_at_login != storage::launch_at_login_enabled()
            && let Err(err) = storage::set_launch_at_login(new.launch_at_login)
        {
            error = Some(json!({ "code": "loginItemFailed", "detail": err.to_string() }));
        }
        new.launch_at_login = storage::launch_at_login_enabled();

        let geometry_changed = new.side != self.settings.side || new.width != self.settings.width;
        let sync_changed = new.sync != self.settings.sync;
        let side_changed = new.side != self.settings.side;
        self.settings = new;
        if let Err(err) = self.storage.save_settings(&self.settings) {
            error = Some(json!({ "code": "settingsSaveFailed", "detail": err.to_string() }));
        }
        if side_changed {
            let _ = self._handle_view.evaluate_script(&format!("document.body.className='{}'", self.settings.side));
        }
        if sync_changed {
            self.syncer.next_periodic = None;
            if self.settings.sync.enabled {
                self.request_sync(Duration::from_millis(500));
            } else {
                self.syncer.due = None;
                self.syncer.status = "idle";
                self.syncer.error = None;
                self.emit(self.sync_status_json());
            }
        }
        if geometry_changed && self.shown {
            native::set_frame(self.panel_ns(), self.panel_frames().0);
        }
        self.update_handle();
        if let Some(tray) = &self.tray {
            tray.update(&self.settings, self.hotkey_label().as_deref());
        }
        self.emit_settings(error);
    }

    fn register_hotkey(&mut self, spec: &str) -> Result<(), String> {
        if let Some(old) = self.hotkey.take() {
            let _ = self.hotkeys.unregister(old);
        }
        if spec.trim().is_empty() {
            return Ok(());
        }
        let hk: HotKey = spec.parse().map_err(|e| format!("{e}"))?;
        self.hotkeys.register(hk).map_err(|e| e.to_string())?;
        self.hotkey = Some(hk);
        Ok(())
    }

    fn hotkey_label(&self) -> Option<String> {
        self.hotkey.map(|_| hotkey_symbols(&self.settings.hotkey))
    }

    fn request_quit(&mut self) {
        // Let the UI flush any pending edit first; it answers with {cmd:"quit"}.
        self.emit(json!({ "type": "flushAndQuit" }));
        self.quit_deadline = Some(Instant::now() + Duration::from_millis(1500));
    }

    // ---------------------------------------------------------------- events

    fn on_user_event(&mut self, ev: UserEvent) {
        match ev {
            UserEvent::Ipc(raw) => self.on_ipc(&raw),
            UserEvent::SyncFetched { token, result, cache } => self.on_sync_fetched(token, result, cache),
            UserEvent::SyncPushed { token, result, cache } => self.on_sync_pushed(token, result, cache),
            UserEvent::SyncTested(result) => self.on_sync_tested(result),
            UserEvent::HandleIpc(raw) => {
                if raw == "click" && self.last_hide.elapsed() > Duration::from_millis(250) {
                    self.show(Reveal::Focus);
                }
            }
            UserEvent::HotKey(ev) => {
                if ev.state() == HotKeyState::Pressed && self.hotkey.is_some_and(|h| h.id() == ev.id()) {
                    self.toggle();
                }
            }
            UserEvent::Tray(ev) => {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                    if self.shown {
                        self.hide();
                    } else if self.last_hide.elapsed() > Duration::from_millis(250) {
                        self.show(Reveal::Focus);
                    }
                }
            }
            UserEvent::Menu(ev) => match ev.id.0.as_str() {
                tray::ID_TOGGLE => self.toggle(),
                tray::ID_NEW_NOTE => {
                    self.show(Reveal::Focus);
                    self.emit(json!({ "type": "command", "name": "newNote" }));
                }
                tray::ID_SETTINGS => {
                    self.show(Reveal::Focus);
                    self.emit(json!({ "type": "command", "name": "settings" }));
                }
                tray::ID_HIDE => self.hide(),
                tray::ID_LOGIN => {
                    let mut s = self.settings.clone();
                    s.launch_at_login = !storage::launch_at_login_enabled();
                    self.apply_settings(s);
                }
                tray::ID_QUIT => self.request_quit(),
                tray::ID_SYNC => self.start_sync(),
                _ => {}
            },
            UserEvent::External(cmd) => match cmd.trim() {
                "show" => self.show(Reveal::Focus),
                "hide" => self.hide(),
                "toggle" => {
                    if self.shown {
                        self.hide();
                    } else {
                        self.show(Reveal::Focus);
                    }
                }
                "quit" => self.request_quit(),
                "sync" => self.start_sync(),
                // Debug builds only: run JS in the panel (used for end-to-end testing).
                other if cfg!(debug_assertions) && other.starts_with("eval:") => {
                    let _ = self.panel_view.evaluate_script(&other["eval:".len()..]);
                }
                _ => {}
            },
        }
    }
}

/// "Control+Alt+KeyN" -> "⌃⌥N"
fn hotkey_symbols(spec: &str) -> String {
    let mut out = String::new();
    for part in spec.split('+') {
        let p = part.trim();
        match p.to_ascii_lowercase().as_str() {
            "control" | "ctrl" => out.push('⌃'),
            "alt" | "option" => out.push('⌥'),
            "shift" => out.push('⇧'),
            "super" | "cmd" | "command" | "meta" | "cmdorctrl" => out.push('⌘'),
            _ => {
                let key = p.strip_prefix("Key").or_else(|| p.strip_prefix("Digit")).unwrap_or(p);
                out.push_str(match key {
                    "Space" => "Space",
                    "Backquote" => "`",
                    "Minus" => "-",
                    "Equal" => "=",
                    "BracketLeft" => "[",
                    "BracketRight" => "]",
                    "Backslash" => "\\",
                    "Semicolon" => ";",
                    "Quote" => "'",
                    "Comma" => ",",
                    "Period" => ".",
                    "Slash" => "/",
                    other => other,
                });
            }
        }
    }
    out
}

fn open_path_or_url(target: &str) {
    let _ = std::process::Command::new("/usr/bin/open").arg(target).spawn();
}

// ---------------------------------------------------------------------------
// Embedded web UI
// ---------------------------------------------------------------------------

mod assets {
    include!(concat!(env!("OUT_DIR"), "/assets.rs"));
}

fn embedded(path: &str) -> Option<&'static [u8]> {
    assets::ASSETS.iter().find(|(p, _)| *p == path).map(|(_, bytes)| *bytes)
}

/// A relative path under ui/ with no way out of it.
fn safe_ui_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && path.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && !c.starts_with('.'))
}

const HANDLE_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><style>
html,body{margin:0;height:100%;background:transparent;overflow:hidden;cursor:pointer;-webkit-user-select:none}
.tab{position:absolute;top:4px;bottom:4px;width:7px;border-radius:5px;
  background:rgba(70,74,78,.55);border:1px solid rgba(255,255,255,.55);
  box-shadow:0 1px 6px rgba(0,0,0,.35);transition:width .15s ease,background .15s ease}
body.right .tab{right:3px} body.left .tab{left:3px}
body:hover .tab{width:9px;background:rgba(90,96,100,.8)}
</style></head><body class="SIDE"><div class="tab"></div><script>
document.addEventListener('mousedown',function(e){e.preventDefault();window.ipc.postMessage('click')});
document.addEventListener('contextmenu',function(e){e.preventDefault()});
</script></body></html>"#;

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "txt" | "md" => "text/plain; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
}

fn serve(images: &Path, dev_ui: Option<&Path>, req: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = req.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };

    let body: Option<Cow<'static, [u8]>> = if let Some(name) = path.strip_prefix("img/") {
        Storage::read_image_from(images, name).map(Cow::Owned)
    } else if !safe_ui_path(path) {
        None
    } else if let Some(dir) = dev_ui {
        // Development: read straight from disk so a reload (⌘R) picks up edits.
        std::fs::read(dir.join(path)).ok().map(Cow::Owned)
    } else {
        embedded(path).map(Cow::Borrowed)
    };

    match body {
        Some(body) => Response::builder()
            .header(CONTENT_TYPE, mime_for(path))
            .header("Cache-Control", "no-store")
            .body(body)
            .unwrap(),
        None => Response::builder().status(StatusCode::NOT_FOUND).body(Cow::Borrowed(&b""[..])).unwrap(),
    }
}

// ---------------------------------------------------------------------------
// Single instance: a second launch just asks the running one to show itself.
// ---------------------------------------------------------------------------

fn hand_off_to_running_instance(sock: &PathBuf, command: &str) -> bool {
    match UnixStream::connect(sock) {
        Ok(mut s) => {
            let _ = s.write_all(command.as_bytes());
            true
        }
        Err(_) => false,
    }
}

/// `floatnotes --toggle | --show | --hide | --quit` remote-controls a running
/// instance (handy for Raycast, Alfred or Shortcuts). Plain launch == `--show`.
fn remote_command() -> Option<String> {
    let mut cmd = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        cmd = match arg.as_str() {
            "--toggle" => Some("toggle".to_string()),
            "--show" => Some("show".to_string()),
            "--hide" => Some("hide".to_string()),
            "--quit" => Some("quit".to_string()),
            "--sync" => Some("sync".to_string()),
            "--eval" if cfg!(debug_assertions) => args.next().map(|js| format!("eval:{js}")),
            _ => cmd,
        };
    }
    cmd
}

fn listen_for_other_instances(sock: PathBuf, proxy: EventLoopProxy<UserEvent>) {
    let _ = std::fs::remove_file(&sock);
    let Ok(listener) = UnixListener::bind(&sock) else {
        return;
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut buf = String::new();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = stream.take(1 << 20).read_to_string(&mut buf);
            let _ = proxy.send_event(UserEvent::External(buf));
        }
    });
}

// ---------------------------------------------------------------------------

fn main() {
    let remote = remote_command();
    if let Some(cmd) = remote.as_deref().filter(|c| matches!(*c, "hide" | "quit" | "sync") || c.starts_with("eval:")) {
        // Only meaningful for a running instance; never create anything on disk.
        let _ = hand_off_to_running_instance(&Storage::socket_path_for(&Storage::default_dir()), cmd);
        return;
    }

    let storage = match Storage::open() {
        Ok(s) => s,
        Err(err) => {
            eprintln!("floatnotes: cannot create data directory: {err}");
            std::process::exit(1);
        }
    };
    let sock = storage.socket_path();
    let instance_lock = match storage.lock_instance() {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            // Already running: forward the request and leave.
            if !hand_off_to_running_instance(&sock, remote.as_deref().unwrap_or("show")) {
                eprintln!("floatnotes: already running, but it isn't answering on {}", sock.display());
            }
            return;
        }
        Err(err) => {
            eprintln!("floatnotes: couldn't take the instance lock ({err}); continuing");
            None
        }
    };
    storage.daily_backup();

    let start_hidden = std::env::args().any(|a| a == "--hidden");
    let mut settings = storage.load_settings();
    settings.launch_at_login = storage::launch_at_login_enabled();

    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    event_loop.set_activation_policy(ActivationPolicy::Accessory);
    let proxy = event_loop.create_proxy();
    listen_for_other_instances(sock.clone(), proxy.clone());

    let screen = native::screens()
        .first()
        .copied()
        .unwrap_or(Screen { frame: Rect::new(0.0, 0.0, 1440.0, 900.0), visible: Rect::new(0.0, 0.0, 1440.0, 875.0) });

    // --- panel window + web view
    let panel = WindowBuilder::new()
        .with_title("FloatNotes")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_visible(false)
        .with_has_shadow(false)
        .with_inner_size(LogicalSize::new(settings.width + GRIP + 2.0 * PAD, 600.0))
        .build(&event_loop)
        .expect("create panel window");
    native::configure_floating_window(panel.ns_window());

    let images = storage.images_dir();
    let dev_ui = std::env::var_os("FLOATNOTES_UI_DIR").map(PathBuf::from);
    let ipc_proxy = proxy.clone();
    let panel_view = WebViewBuilder::new()
        .with_url(format!("{SCHEME}://localhost/index.html"))
        .with_transparent(true)
        .with_accept_first_mouse(true)
        .with_hotkeys_zoom(false)
        .with_back_forward_navigation_gestures(false)
        .with_custom_protocol(SCHEME.into(), move |_id, req| serve(&images, dev_ui.as_deref(), &req))
        .with_navigation_handler(|url| url.starts_with(&format!("{SCHEME}://")) || url == "about:blank")
        .with_ipc_handler(move |req: Request<String>| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.into_body()));
        })
        .build(&panel)
        .expect("create panel web view");

    // --- pull tab shown at the screen edge while the panel is hidden
    let handle = WindowBuilder::new()
        .with_title("FloatNotes Tab")
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        .with_visible(false)
        .with_focusable(false)
        .with_has_shadow(false)
        .with_inner_size(LogicalSize::new(HANDLE_W, HANDLE_H))
        .build(&event_loop)
        .expect("create tab window");
    native::configure_floating_window(handle.ns_window());
    let handle_proxy = proxy.clone();
    let handle_view = WebViewBuilder::new()
        .with_html(HANDLE_HTML.replace("SIDE", &settings.side))
        .with_transparent(true)
        .with_accept_first_mouse(true)
        .with_ipc_handler(move |req: Request<String>| {
            let _ = handle_proxy.send_event(UserEvent::HandleIpc(req.into_body()));
        })
        .build(&handle)
        .expect("create tab web view");

    // --- global shortcut, menu & tray event plumbing
    let hotkeys = GlobalHotKeyManager::new().expect("global hotkey manager");
    {
        let p = proxy.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |e| {
            let _ = p.send_event(UserEvent::HotKey(e));
        }));
        let p = proxy.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| {
            let _ = p.send_event(UserEvent::Menu(e));
        })));
        let p = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |e| {
            let _ = p.send_event(UserEvent::Tray(e));
        }));
    }

    let first_run = storage.is_first_run();
    let mut app = App {
        storage,
        settings,
        panel,
        panel_view,
        handle,
        _handle_view: handle_view,
        hotkeys,
        hotkey: None,
        hotkey_error: None,
        tray: None,
        proxy: proxy.clone(),
        syncer: Syncer { status: "idle", ..Default::default() },
        secret: None,
        _app_menu: None,
        screen,
        shown: false,
        ui_ready: false,
        show_when_ready: !start_hidden || first_run,
        opened_by_hover: false,
        prev_app: None,
        hover_since: None,
        leave_since: None,
        order_out_at: None,
        last_hide: Instant::now() - Duration::from_secs(10),
        last_screen_check: Instant::now(),
        quit_deadline: None,
        exit: false,
    };
    let spec = app.settings.hotkey.clone();
    if let Err(err) = app.register_hotkey(&spec) {
        app.hotkey_error = Some(json!({ "code": "hotkeyUnavailable", "key": hotkey_symbols(&spec), "detail": err }));
    }
    app.syncer.state =
        app.storage.load_json(SYNC_STATE).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    app.syncer.cache =
        app.storage.load_json(SYNC_CACHE).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    // Only touch the Keychain if sync was ever configured.
    if !app.settings.sync.access_key.is_empty() {
        app.secret = sync::load_secret();
    }

    let mut instance_lock = instance_lock;

    event_loop.run(move |event, _target, control_flow| {
        match event {
            Event::NewEvents(StartCause::Init) => {
                app._app_menu = Some(tray::install_app_menu());
                app.tray = tray::Tray::new(&app.settings, app.hotkey_label().as_deref());
            }
            Event::UserEvent(ev) => app.on_user_event(ev),
            Event::WindowEvent { window_id, event, .. } if window_id == app.panel.id() => match event {
                WindowEvent::Focused(true) => {
                    app.opened_by_hover = false;
                    app.leave_since = None;
                }
                WindowEvent::Focused(false) if app.shown && app.settings.hide_on_blur && !app.opened_by_hover => {
                    app.hide();
                }
                _ => {}
            },
            Event::LoopDestroyed => {
                let _ = std::fs::remove_file(&sock);
                drop(instance_lock.take());
            }
            _ => {}
        }

        app.tick();
        *control_flow = app.control_flow();
    });
}

#[cfg(test)]
mod tests {
    use super::hotkey_symbols;

    #[test]
    fn ui_assets_are_embedded() {
        for path in ["index.html", "js/main.js", "css/base.css", "vendor/markdown-it.mjs"] {
            assert!(super::embedded(path).is_some(), "{path} missing");
        }
        assert!(super::safe_ui_path("js/main.js"));
        for bad in ["../secret", "js/../../x", "/etc/passwd", ".hidden", "a//b", ""] {
            assert!(!super::safe_ui_path(bad), "{bad} accepted");
        }
    }

    #[test]
    fn hotkey_labels() {
        assert_eq!(hotkey_symbols("Control+Alt+KeyN"), "⌃⌥N");
        assert_eq!(hotkey_symbols("Shift+Super+Digit2"), "⇧⌘2");
        assert_eq!(hotkey_symbols("Alt+Space"), "⌥Space");
    }
}
