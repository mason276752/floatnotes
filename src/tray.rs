//! Menu-bar icon (left click toggles the panel, right click opens a menu) and
//! the application's main menu, which an accessory app never shows but which
//! macOS needs so that ⌘C / ⌘V / ⌘Z / ⌘Q work inside the web view.

use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{AboutMetadata, CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::storage::Settings;

pub const ID_TOGGLE: &str = "toggle";
pub const ID_NEW_NOTE: &str = "new-note";
pub const ID_SETTINGS: &str = "settings";
pub const ID_HIDE: &str = "hide";
pub const ID_LOGIN: &str = "login";
pub const ID_QUIT: &str = "quit";

/// Menu-bar strings: (show/hide, new note, settings, launch at login, sync now, quit).
struct Texts {
    toggle: &'static str,
    new_note: &'static str,
    settings: &'static str,
    login: &'static str,
    sync: &'static str,
    quit: &'static str,
}

fn texts(language: &str) -> Texts {
    match language {
        "en" => Texts {
            toggle: "Show / Hide FloatNotes",
            new_note: "New Note",
            settings: "Settings…",
            login: "Launch at Login",
            sync: "Sync Now",
            quit: "Quit FloatNotes",
        },
        "zh-CN" => Texts {
            toggle: "显示／隐藏 FloatNotes",
            new_note: "新建笔记",
            settings: "设置…",
            login: "登录时启动",
            sync: "立即同步",
            quit: "退出 FloatNotes",
        },
        "ja" => Texts {
            toggle: "FloatNotes を表示／隠す",
            new_note: "新規メモ",
            settings: "設定…",
            login: "ログイン時に起動",
            sync: "今すぐ同期",
            quit: "FloatNotes を終了",
        },
        _ => Texts {
            toggle: "顯示／隱藏 FloatNotes",
            new_note: "新增筆記",
            settings: "設定…",
            login: "登入時啟動",
            sync: "立即同步",
            quit: "結束 FloatNotes",
        },
    }
}

pub const ID_SYNC: &str = "sync-now";

pub struct Tray {
    _icon: TrayIcon,
    toggle: MenuItem,
    new_note: MenuItem,
    prefs: MenuItem,
    login: CheckMenuItem,
    sync: MenuItem,
    quit: MenuItem,
}

impl Tray {
    pub fn new(settings: &Settings, hotkey_label: Option<&str>) -> Option<Tray> {
        let toggle = MenuItem::with_id(ID_TOGGLE, "", true, None);
        let new_note = MenuItem::with_id(ID_NEW_NOTE, "", true, None);
        let prefs = MenuItem::with_id(ID_SETTINGS, "", true, None);
        let login = CheckMenuItem::with_id(ID_LOGIN, "", true, settings.launch_at_login, None);
        let sync = MenuItem::with_id(ID_SYNC, "", settings.sync.enabled, None);
        let quit = MenuItem::with_id(ID_QUIT, "", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &toggle,
            &new_note,
            &PredefinedMenuItem::separator(),
            &prefs,
            &login,
            &sync,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .ok()?;

        let icon = TrayIconBuilder::new()
            .with_icon_templated(menu_bar_icon())
            .with_tooltip("FloatNotes")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| eprintln!("floatnotes: tray icon unavailable: {e}"))
            .ok()?;

        let tray = Tray { _icon: icon, toggle, new_note, prefs, login, sync, quit };
        tray.update(settings, hotkey_label);
        Some(tray)
    }

    pub fn update(&self, settings: &Settings, hotkey_label: Option<&str>) {
        let t = texts(&settings.language);
        self.login.set_checked(settings.launch_at_login);
        self.toggle.set_text(match hotkey_label {
            Some(k) => format!("{}    {k}", t.toggle),
            None => t.toggle.to_string(),
        });
        self.new_note.set_text(t.new_note);
        self.prefs.set_text(t.settings);
        self.login.set_text(t.login);
        self.sync.set_text(t.sync);
        self.sync.set_enabled(settings.sync.enabled);
        self.quit.set_text(t.quit);
    }
}

pub fn install_app_menu() -> Menu {
    let accel = |s: &str| s.parse::<Accelerator>().ok();
    let menu = Menu::new();
    let app = Submenu::new("FloatNotes", true);
    let _ = app.append_items(&[
        &PredefinedMenuItem::about(
            Some("About FloatNotes"),
            Some(AboutMetadata {
                name: Some("FloatNotes".into()),
                version: Some(env!("CARGO_PKG_VERSION").into()),
                comments: Some("Notes that float at the edge of your screen.".into()),
                ..Default::default()
            }),
        ),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(ID_SETTINGS, "Settings…", true, accel("CmdOrCtrl+Comma")),
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id(ID_HIDE, "Hide Panel", true, accel("CmdOrCtrl+KeyW")),
        &MenuItem::with_id(ID_QUIT, "Quit FloatNotes", true, accel("CmdOrCtrl+KeyQ")),
    ]);
    let edit = Submenu::new("Edit", true);
    let _ = edit.append_items(&[
        &PredefinedMenuItem::undo(None),
        &PredefinedMenuItem::redo(None),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::cut(None),
        &PredefinedMenuItem::copy(None),
        &PredefinedMenuItem::paste(None),
        &PredefinedMenuItem::select_all(None),
    ]);
    let _ = menu.append_items(&[&app, &edit]);
    menu.init_for_nsapp();
    menu
}

/// A small "window with a sidebar" glyph, drawn at 2x as a template image so
/// macOS tints it for light / dark menu bars.
fn menu_bar_icon() -> Icon {
    const W: usize = 36;
    const H: usize = 32;
    let mut rgba = vec![0u8; W * H * 4];

    // Signed distance to a rounded box centred at (cx, cy).
    let sd_round_box = |px: f64, py: f64, cx: f64, cy: f64, hw: f64, hh: f64, r: f64| {
        let qx = (px - cx).abs() - (hw - r);
        let qy = (py - cy).abs() - (hh - r);
        let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        outside + qx.max(qy).min(0.0) - r
    };

    let (cx, cy, hw, hh, r, stroke) = (18.0, 16.0, 15.5, 12.0, 5.0, 2.4);
    for y in 0..H {
        for x in 0..W {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            let d = sd_round_box(px, py, cx, cy, hw, hh, r);
            let outline = (0.5 - ((d + stroke / 2.0).abs() - stroke / 2.0)).clamp(0.0, 1.0);
            // Filled side panel on the right third.
            let fill = if px >= 22.5 { (0.5 - d).clamp(0.0, 1.0) } else { 0.0 };
            let a = outline.max(fill);
            let i = (y * W + x) * 4;
            rgba[i + 3] = (a * 255.0).round() as u8;
        }
    }
    Icon::from_rgba_with_scale(rgba, W as u32, H as u32, 2.0).expect("valid icon")
}
