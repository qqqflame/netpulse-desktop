// В релизной сборке под Windows не открывать чёрное окно консоли.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod flags;
mod desktop;
mod i18n;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod icon;
mod updates;
mod net;
mod ping;
mod state;
mod theme;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod tray;
mod widgets;

use eframe::egui::{ViewportBuilder, WindowLevel};

fn main() -> eframe::Result {
    let window_icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/window.png"))
        .expect("embedded NetPulse icon");
    // Окно — маленькое, без рамки и заголовка, поверх остальных; в панели задач его нет.
    // Углы скруглены, поэтому фон окна прозрачный.
    let mut viewport = ViewportBuilder::default()
        .with_title("NetPulse")
        .with_app_id("netpulse")
        .with_inner_size([app::WIDTH, app::START_H])
        .with_decorations(false)
        .with_transparent(true)
        .with_resizable(false)
        // Тень macOS считает по нарисованному, а окно то пустое, то нет: без тени не остаётся её следов.
        .with_has_shadow(false)
        .with_taskbar(false)
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_icon(window_icon);
    // Образец для снимков вёрстки (только отладочная сборка) — обычное окно на экране.
    let demo = cfg!(debug_assertions) && std::env::var_os("NETPULSE_DEMO").is_some();
    if cfg!(target_os = "windows") && !demo {
        // Программа запускается свёрнутой в значок, но первый кадр библиотека показывает сама.
        // Этот кадр пустой и прозрачный; в Windows окно ещё и создаётся за краем экрана — на случай,
        // если прозрачности нет. К значку оно переезжает по щелчку. В macOS так делать нельзя: окно
        // вне экранов не знает плотность пикселей, а по ней считается место у значка.
        viewport = viewport.with_position([-20000.0, -20000.0]);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("NetPulse", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}