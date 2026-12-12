//! Offscreen rendering (`fire --screenshot out.rgba [page]`) used for visual checks without a display.

use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::PhysicalSize;
use std::rc::Rc;

struct OffscreenPlatform {
    window: Rc<MinimalSoftwareWindow>,
}

impl Platform for OffscreenPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
}

pub fn install() -> Rc<MinimalSoftwareWindow> {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(OffscreenPlatform { window: window.clone() })).expect("platform");
    window
}

/// Render the window and write raw RGBA (prefixed by "W H\n") to `path`.
pub fn render(window: &MinimalSoftwareWindow, w: u32, h: u32, path: &str) {
    window.set_size(PhysicalSize::new(w, h));
    let mut buf = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
    for _ in 0..3 {
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        window.draw_if_needed(|r| {
            r.render(&mut buf, w as usize);
        });
    }
    let mut out = format!("{w} {h}\n").into_bytes();
    for p in &buf {
        out.extend_from_slice(&[p.red, p.green, p.blue, 255]);
    }
    std::fs::write(path, out).expect("write screenshot");
}
