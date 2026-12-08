//! The app on the Windows desktop, as Capikoma Desktop 2.0.x was: one copy at a time, the icon by the clock with its
//! menu (Abrir, Pasar a segundo plano, Pausar/Reanudar, Worker para, Iniciar con Windows, Iniciar en segundo plano,
//! Buscar actualizaciones, Salir), the window closed into the background while the worker goes on, started with
//! Windows (`--background`: in the tray), Ctrl+Shift+H to the background. Elsewhere there is no tray: closing quits.
//!
//! The tray's handlers run on the window's thread, from Windows' messages, even while the window is hidden (eframe
//! draws nothing then): they show and hide the window themselves.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;

/// Salir was asked: closing quits instead of going to the background.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// The open page has retouches only in memory (set each frame): quitting goes through the window's close, which keeps them.
static UNSAVED: AtomicBool = AtomicBool::new(false);
static CTX: OnceLock<egui::Context> = OnceLock::new();
/// Buscar actualizaciones (the updater's, registered by update::start).
static CHECK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Started with `--background` and the setting on: the window starts hidden, in the tray.
pub fn starts_hidden() -> bool {
    cfg!(windows) && std::env::args().any(|a| a == "--background") && crate::ui::config::here().is_some_and(|h| h.start_background)
}

pub fn set_check(f: impl Fn() + Send + Sync + 'static) {
    let _ = CHECK.set(Box::new(f));
}

/// There is a tray to go back to (the window can go to the background).
pub fn has_tray() -> bool {
    imp::has_tray()
}

/// The tray and the window's handle, once the window exists.
pub fn init(cc: &eframe::CreationContext<'_>) {
    let _ = CTX.set(cc.egui_ctx.clone());
    #[cfg(not(target_arch = "wasm32"))]
    watch_links(cc.egui_ctx.clone());
    imp::init(cc);
}

/// Each frame: Ctrl+Shift+H to the background, and whether the open page has retouches not saved (Salir with the
/// window hidden shows it for the prompt).
pub fn frame(ctx: &egui::Context, unsaved: bool) {
    UNSAVED.store(unsaved, Ordering::SeqCst);
    if !has_tray() {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::H)) {
        background();
    }
}

/// A close request (the window's X, Alt+F4) goes to the background instead of quitting: there is a tray, the
/// setting says so and Salir wasn't asked. The app's close path asks this first (app::closing).
pub fn to_tray() -> bool {
    has_tray() && !QUITTING.load(Ordering::SeqCst) && crate::ui::config::here().is_some_and(|h| h.close_to_tray)
}

/// The window hidden; the worker and the tray stay.
pub fn background() {
    imp::show(false);
}

pub fn open() {
    imp::show(true);
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

/// Salir: the window's close request, through the app's close path (retouches not saved: its prompt, the window
/// shown for it), or the process ends when it is hidden with nothing to ask.
pub fn quit() {
    QUITTING.store(true, Ordering::SeqCst);
    let ask = UNSAVED.load(Ordering::SeqCst);
    if ask {
        imp::show(true);
    }
    if ask || imp::visible() {
        if let Some(c) = CTX.get() {
            c.send_viewport_cmd(egui::ViewportCommand::Close);
            c.request_repaint();
        }
    } else {
        std::process::exit(0);
    }
}

/// Starting with Windows on or off (the current user's Run list, with `--background`).
pub fn autostart(on: bool) -> Result<(), String> {
    imp::autostart(on)
}

/// Another copy already runs: its window is shown and this one should end.
pub fn another_runs() -> bool {
    imp::another_runs()
}

/// The app's link it was opened with (`capikoma "capikoma://obra/cap"`: Windows runs it so for a link of the
/// scheme the installer registers), handed to the copy that takes it: this one, or the one already open (the
/// second copy ends at once). Kept as a file in the config folder until it is taken.
#[cfg(not(target_arch = "wasm32"))]
pub fn hand_link() {
    let prefix = format!("{}://", crate::link::SCHEME);
    // (or a .koma opened with the app: its path, imported by the copy that takes it)
    if let Some(l) = std::env::args().skip(1).find(|a| a.starts_with(&prefix) || a.to_lowercase().ends_with(".koma")) {
        crate::platform::save_kept("link", "app", &l);
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }
}

/// A link handed over (by this copy's command line or another's): taken once. Looked for twice a second at most.
#[cfg(not(target_arch = "wasm32"))]
pub fn link_arrived() -> Option<String> {
    static LOOKED: std::sync::Mutex<Option<web_time::Instant>> = std::sync::Mutex::new(None);
    let mut at = LOOKED.lock().ok()?;
    let now = web_time::Instant::now();
    if at.is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(500)) {
        return None;
    }
    *at = Some(now);
    if !crate::platform::has_kept("link", "app") {
        return None;
    }
    crate::platform::take_kept("link", "app").map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

/// While the window is idle (eframe draws nothing), a link handed over by another copy still gets a frame.
#[cfg(not(target_arch = "wasm32"))]
fn watch_links(ctx: egui::Context) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(700));
            if crate::platform::has_kept("link", "app") {
                ctx.request_repaint();
            }
        }
    });
}

#[cfg(not(windows))]
mod imp {
    pub fn has_tray() -> bool {
        false
    }
    pub fn init(_: &eframe::CreationContext<'_>) {}
    pub fn show(_: bool) {}
    pub fn visible() -> bool {
        true
    }
    pub fn autostart(_: bool) -> Result<(), String> {
        Err("solo en Windows".into())
    }
    pub fn another_runs() -> bool {
        false
    }
}

#[cfg(windows)]
mod imp {
    use super::{CHECK, QUITTING};
    use crate::worker::{self, Scope};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicIsize, Ordering};
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
    use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, IsIconic, IsWindowVisible, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
    };

    static HWND_: AtomicIsize = AtomicIsize::new(0);
    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const RUN_VALUE: &str = "Capikoma";
    const SHOW: &str = "Local\\Capikoma.show";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn hwnd() -> HWND {
        HWND_.load(Ordering::SeqCst) as HWND
    }

    struct Tray {
        _icon: TrayIcon,
        line: MenuItem,
        pause: MenuItem,
        scopes: Vec<(Scope, CheckMenuItem)>,
        autostart: CheckMenuItem,
        background: CheckMenuItem,
    }

    thread_local! {
        static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    }

    pub fn has_tray() -> bool {
        TRAY.with(|t| t.borrow().is_some())
    }

    /// Waits for a second copy's word: an event, because the window's title changes with the page and a hidden window
    /// draws nothing (`open` gives it its frame).
    fn listen_for_a_second_copy() {
        std::thread::spawn(|| unsafe {
            let e = CreateEventW(std::ptr::null(), 0, 0, wide(SHOW).as_ptr());
            if e.is_null() {
                return;
            }
            while WaitForSingleObject(e, INFINITE) == WAIT_OBJECT_0 {
                super::open();
            }
        });
    }

    pub fn init(cc: &eframe::CreationContext<'_>) {
        use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle()
            && let RawWindowHandle::Win32(w) = h.as_raw()
        {
            HWND_.store(w.hwnd.get(), Ordering::SeqCst);
        }
        listen_for_a_second_copy();
        if worker::machine().is_none() {
            return;
        }
        match build() {
            Ok(t) => TRAY.with(|c| *c.borrow_mut() = Some(t)),
            Err(e) => log::warn!("bandeja: {e}"),
        }
        refresh();
        // (a click on the icon opens the window; hovering it brings its lines up to date)
        TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| match e {
            TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => super::open(),
            _ => refresh(),
        }));
        MenuEvent::set_event_handler(Some(|e: MenuEvent| on_menu(e.id().as_ref())));
    }

    fn build() -> Result<Tray, String> {
        let e = |e: tray_icon::menu::Error| e.to_string();
        let line = MenuItem::with_id("line", "Abriendo", false, None);
        let open = MenuItem::with_id("open", "Abrir Capikoma", true, None);
        let bg = MenuItem::with_id("bg", "Pasar a segundo plano\tCtrl+Shift+H", true, None);
        let pause = MenuItem::with_id("pause", "Pausar el worker", true, None);
        let scopes: Vec<(Scope, CheckMenuItem)> =
            Scope::ALL.iter().map(|s| (*s, CheckMenuItem::with_id(format!("scope:{}", s.label()), s.label(), true, false, None))).collect();
        let scope_menu = Submenu::with_id("scope", "Worker para", true);
        for (_, i) in &scopes {
            scope_menu.append(i).map_err(e)?;
        }
        let autostart = CheckMenuItem::with_id("autostart", "Iniciar con Windows", true, false, None);
        let background = CheckMenuItem::with_id("startbg", "Iniciar en segundo plano", true, false, None);
        let update = MenuItem::with_id("update", "Buscar actualizaciones", true, None);
        let quit = MenuItem::with_id("quit", "Salir", true, None);
        let menu = Menu::new();
        let sep = PredefinedMenuItem::separator;
        menu.append_items(&[&line, &sep(), &open, &bg, &sep(), &pause, &scope_menu, &sep(), &autostart, &background, &sep(), &update, &quit]).map_err(e)?;
        let icon = icon()?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Capikoma")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray { _icon: tray, line, pause, scopes, autostart, background })
    }

    fn icon() -> Result<tray_icon::Icon, String> {
        let img = image::load_from_memory(include_bytes!("../assets/icon-256.png")).map_err(|e| e.to_string())?;
        let img = img.resize(32, 32, image::imageops::FilterType::Lanczos3).to_rgba8();
        let (w, h) = img.dimensions();
        tray_icon::Icon::from_rgba(img.into_raw(), w, h).map_err(|e| e.to_string())
    }

    /// The menu and the tooltip as the worker is now.
    pub fn refresh() {
        let Some(m) = worker::machine() else { return };
        let h = m.here();
        TRAY.with(|t| {
            let t = t.borrow();
            let Some(t) = t.as_ref() else { return };
            t.line.set_text(&h.line);
            t.pause.set_text(if h.paused { "Reanudar el worker" } else { "Pausar el worker" });
            t.pause.set_enabled(h.scope != Scope::Off);
            for (s, i) in &t.scopes {
                i.set_checked(*s == h.scope);
            }
            t.autostart.set_checked(h.autostart);
            t.background.set_checked(h.start_background);
            t.background.set_enabled(h.autostart);
            let tip = if h.device.is_empty() { format!("Capikoma: {}", h.line) } else { format!("Capikoma: {}\nManga LaMa: {}", h.line, h.device) };
            // (Windows cuts a tooltip at 127 characters)
            let _ = t._icon.set_tooltip(Some(tip.chars().take(120).collect::<String>()));
        });
    }

    fn on_menu(id: &str) {
        let Some(m) = worker::machine() else { return };
        let h = m.here();
        let r = match id {
            "open" => {
                super::open();
                Ok(())
            }
            "bg" => {
                super::background();
                Ok(())
            }
            "pause" => {
                m.toggle_pause();
                Ok(())
            }
            "autostart" => m.set_autostart(!h.autostart),
            "startbg" => m.set_start_background(!h.start_background),
            "update" => {
                if let Some(f) = CHECK.get() {
                    f();
                }
                Ok(())
            }
            "quit" => {
                super::quit();
                Ok(())
            }
            _ => match id.strip_prefix("scope:").and_then(|l| Scope::ALL.into_iter().find(|s| s.label() == l)) {
                Some(s) => m.set_scope(s),
                None => Ok(()),
            },
        };
        if let Err(e) = r {
            capikoma_core::warn!("{e}");
        }
        refresh();
        if let Some(c) = super::CTX.get() {
            c.request_repaint();
        }
    }

    pub fn visible() -> bool {
        let w = hwnd();
        !w.is_null() && unsafe { IsWindowVisible(w) } != 0
    }

    pub fn show(on: bool) {
        let w = hwnd();
        if w.is_null() {
            return;
        }
        unsafe {
            if on {
                ShowWindow(w, if IsIconic(w) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(w);
            } else if !QUITTING.load(Ordering::SeqCst) {
                ShowWindow(w, SW_HIDE);
            }
        }
    }

    pub fn autostart(on: bool) -> Result<(), String> {
        let r = unsafe {
            if on {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let cmd = wide(&format!("\"{}\" --background", exe.display()));
                RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(RUN_VALUE).as_ptr(), REG_SZ, cmd.as_ptr().cast(), (cmd.len() * 2) as u32)
            } else {
                let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(RUN_VALUE).as_ptr());
                // (not there: already off)
                if r == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND { 0 } else { r }
            }
        };
        if r == 0 { Ok(()) } else { Err(format!("Windows no dejó cambiar el inicio automático (error {r})")) }
    }

    /// A named mutex per user session: the second copy tells the first one to show its window, and ends.
    pub fn another_runs() -> bool {
        unsafe {
            let m = CreateMutexW(std::ptr::null(), 0, wide("Local\\Capikoma.app").as_ptr());
            if m.is_null() || GetLastError() != ERROR_ALREADY_EXISTS {
                return false;
            }
            // (Windows gives the foreground to the copy the person just opened: it hands that over. It stays a moment,
            // for the first one to take it. Starting with Windows brings nothing to the front.)
            if !std::env::args().any(|a| a == "--background") {
                AllowSetForegroundWindow(ASFW_ANY);
                let e = CreateEventW(std::ptr::null(), 0, 0, wide(SHOW).as_ptr());
                if !e.is_null() {
                    SetEvent(e);
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    CloseHandle(e);
                }
            }
            true
        }
    }
}
