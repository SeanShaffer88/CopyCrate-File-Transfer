use std::{
    mem::size_of,
    time::{Duration, Instant},
};

use eframe::egui;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        HiDpi::GetDpiForWindow,
        WindowsAndMessaging::{
            GetWindowRect, IsIconic, IsZoomed, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
            SetWindowPos,
        },
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Display {
    handle: usize,
    dpi: u32,
    work: [i32; 4],
}

#[derive(Default)]
pub(super) struct WindowFit {
    display: Option<Display>,
    due: Option<Instant>,
}

impl WindowFit {
    pub(super) fn observe(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Ok(raw) = frame.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = raw.as_raw() else {
            return;
        };
        let hwnd = HWND(handle.hwnd.get() as *mut _);
        // The eframe window handle is borrowed for this call and valid on this UI thread.
        let Some(display) = (unsafe { display_for(hwnd) }) else {
            return;
        };
        let now = Instant::now();
        if self.display != Some(display) {
            self.display = Some(display);
            // Let the window backend apply its WM_DPICHANGED sizing before observing bounds.
            self.due = Some(now + Duration::from_millis(160));
        }
        let Some(due) = self.due else {
            return;
        };
        if now < due {
            ctx.request_repaint_after(due.saturating_duration_since(now));
            return;
        }
        self.due = None;
        // Query and resize only this owned, normal root window. Preserve maximized and minimized state.
        unsafe {
            if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
                return;
            }
            let mut outer = RECT::default();
            if GetWindowRect(hwnd, &mut outer).is_err() {
                return;
            }
            if let Some([x, y, width, height]) = fit(bounds(outer), display.work) {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
                );
            }
        }
    }
}

fn bounds(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

unsafe fn display_for(hwnd: HWND) -> Option<Display> {
    // Caller supplies a valid borrowed window. All other handles come from Windows.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let dpi = GetDpiForWindow(hwnd);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if monitor.0.is_null() || dpi == 0 || !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        Some(Display {
            handle: monitor.0 as usize,
            dpi,
            work: bounds(info.rcWork),
        })
    }
}

fn fit([l, t, r, b]: [i32; 4], [wl, wt, wr, wb]: [i32; 4]) -> Option<[i32; 4]> {
    let width = r.checked_sub(l)?;
    let height = b.checked_sub(t)?;
    let cap_width = wr.checked_sub(wl)?;
    let cap_height = wb.checked_sub(wt)?;
    if width <= 0 || height <= 0 || cap_width <= 0 || cap_height <= 0 {
        return None;
    }
    // Do not snap or reposition a window that already fits. Correct only an overflow
    // caused by a change of monitor, DPI or work area, not every user drag.
    if l >= wl && t >= wt && r <= wr && b <= wb {
        return None;
    }
    let new_width = width.min(cap_width);
    let new_height = height.min(cap_height);
    Some([
        l.clamp(wl, wr - new_width),
        t.clamp(wt, wb - new_height),
        new_width,
        new_height,
    ])
}

#[cfg(test)]
mod tests {
    use super::fit;
    #[test]
    fn fits_scaled_window_above_taskbar() {
        assert_eq!(
            fit([1032, 8, 2224, 874], [1024, 0, 2624, 828]),
            Some([1032, 0, 1192, 828])
        );
        assert_eq!(fit([8, 8, 804, 587], [0, 0, 1024, 720]), None);
    }
    #[test]
    fn keeps_negative_origins_and_refuses_invalid_geometry() {
        assert_eq!(fit([-1550, 32, -600, 650], [-1600, 0, 0, 900]), None);
        assert_eq!(
            fit([-1700, 36, -500, 660], [-1600, 0, 0, 900]),
            Some([-1600, 36, 1200, 624])
        );
        assert_eq!(fit([0, 0, 10, 10], [0, 0, 0, 20]), None);
        assert_eq!(fit([i32::MIN, 0, i32::MAX, 10], [0, 0, 20, 20]), None);
    }
}
