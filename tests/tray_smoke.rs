//! Native smoke check: run on the desktop thread, not in the libtest thread pool.
//! No network workers, settings, notifications or login items are touched.
// Included modules also contain libtest-only imports; this harness has its own main.
#![allow(dead_code, unused_imports)]

#[cfg(any(windows, target_os = "macos"))]
#[path = "../src/icon.rs"]
mod icon;
#[cfg(any(windows, target_os = "macos"))]
#[path = "../src/i18n.rs"]
mod i18n;
#[cfg(any(windows, target_os = "macos"))]
#[path = "../src/state.rs"]
mod state;
#[cfg(any(windows, target_os = "macos"))]
#[path = "../src/tray.rs"]
mod tray;

#[cfg(any(windows, target_os = "macos"))]
fn main() {
    if std::env::var_os("NETPULSE_TEST_TRAY").is_none() {
        println!("Native tray smoke: set NETPULSE_TEST_TRAY=1 on a desktop to run");
        return;
    }
    use winit::platform::pump_events::EventLoopExtPumpEvents;
    let mut events = winit::event_loop::EventLoop::new().expect("native event loop");
    let mut tray = tray::Tray::new(std::sync::Arc::new(|| {})).expect("native status item");
    for (lang, status, title) in [("en", icon::Status::Online, "🇯🇵"), ("ru", icon::Status::Offline, "")] {
        i18n::set_language(lang);
        tray.update(&tray::View { status, title: title.into(), tooltip: "NetPulse".into() });
        #[allow(deprecated)]
        events.pump_events(Some(std::time::Duration::from_millis(200)), |_, _| {});
        println!("Native tray: {lang} {status:?}, bounds: {:?}", tray.rect());
    }
    drop(tray);
    println!("Native tray created, updated and dropped");
}

#[cfg(not(any(windows, target_os = "macos")))]
fn main() {}
