//! The desktop app (`capikoma [--url <server>]`) and the browser's entry point (trunk builds this file to wasm32).

// (a release build on Windows opens no console window beside the app)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

/// The system allocator, telling telemetry about an allocation that fails before Rust aborts (a crash with no panic:
/// Windows shows 0xc0000409; 3.75.4 closed so while zooming with three languages).
#[cfg(not(target_arch = "wasm32"))]
struct Noted;

#[cfg(not(target_arch = "wasm32"))]
// SAFETY: every call goes to the system allocator as it is; only a null result is looked at.
unsafe impl std::alloc::GlobalAlloc for Noted {
    unsafe fn alloc(&self, l: std::alloc::Layout) -> *mut u8 {
        let p = unsafe { std::alloc::System.alloc(l) };
        if p.is_null() {
            failed(l.size());
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: std::alloc::Layout) -> *mut u8 {
        let p = unsafe { std::alloc::System.alloc_zeroed(l) };
        if p.is_null() {
            failed(l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: std::alloc::Layout, size: usize) -> *mut u8 {
        let q = unsafe { std::alloc::System.realloc(p, l, size) };
        if q.is_null() {
            failed(size);
        }
        q
    }
}

/// Once per run (writing it allocates too).
#[cfg(not(target_arch = "wasm32"))]
fn failed(size: usize) {
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !ONCE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        capikoma_app::telemetry::thread::oom(size);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[global_allocator]
static ALLOC: Noted = Noted;

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    env_logger::init();
    // (an invitation's link it was opened with goes to the copy that takes it; a second copy shows the first one's
    // window: one worker per PC)
    capikoma_app::desk::hand_link();
    if capikoma_app::desk::another_runs() {
        return Ok(());
    }
    capikoma_app::telemetry::thread::start();
    capikoma_app::worker::Machine::start(&capikoma_app::platform::server());
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon-256.png")).ok();
    // (the window as it was left: its size, place and maximized)
    let viewport = eframe::egui::ViewportBuilder::default().with_title(capikoma_app::title()).with_visible(!capikoma_app::desk::starts_hidden());
    let mut viewport = capikoma_app::window::Kept::viewport(capikoma_app::window::load(), viewport);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Wgpu, ..Default::default() };
    let r = eframe::run_native("Capikoma", options, Box::new(|cc| Ok(Box::new(capikoma_app::CapikomaApp::new(cc)))));
    if let Err(e) = &r {
        started_wrong(&e.to_string());
    }
    r
}

/// The window didn't start (a graphics card whose Vulkan driver fails, no device at all): it was closing with no word,
/// a release build on Windows has no console. Kept for telemetry; then once more on DirectX 12 (a new process: an event
/// loop can't be made twice in one), and if that failed too, a message that says what happened and what to do.
#[cfg(not(target_arch = "wasm32"))]
fn started_wrong(why: &str) {
    let tried = std::env::var("WGPU_BACKEND").unwrap_or_else(|_| "auto".into());
    capikoma_app::telemetry::thread::start_failed(why, &tried);
    if cfg!(windows) && tried == "auto"
        && let Ok(me) = std::env::current_exe()
        && std::process::Command::new(me).args(std::env::args().skip(1)).env("WGPU_BACKEND", "dx12").spawn().is_ok()
    {
        return;
    }
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Capikoma no pudo abrir su ventana")
        .set_description(format!(
            "La tarjeta gráfica de esta PC no dejó dibujar la ventana ({why}).\n\nActualiza el driver de la tarjeta gráfica desde la página de su fabricante (Intel, AMD o NVIDIA) y vuelve a abrir Capikoma. Si sigue igual, avisa en el Discord con este mensaje."
        ))
        .show();
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;
    let canvas = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("capikoma"))
        .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .expect("the page has no #capikoma canvas");
    wasm_bindgen_futures::spawn_local(async move {
        let r = eframe::WebRunner::new().start(canvas, eframe::WebOptions::default(), Box::new(|cc| Ok(Box::new(capikoma_app::CapikomaApp::new(cc))))).await;
        if let Err(e) = r {
            web_sys::console::error_1(&e);
        }
    });
}
