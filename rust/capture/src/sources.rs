//! Enumerate real displays, visible windows (PerMonitorV2 HiDPI + DWM cloaked filter), and audio mics.
use serde::Serialize;
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, GetWindowRect, IsIconic, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
};
use windows_capture::monitor::Monitor;
use windows_capture::window::Window;

/// Enable Per-Monitor V2 DPI awareness so all window/monitor coordinates are real physical pixels.
pub fn enable_per_monitor_dpi_v2() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub device_name: String,
    pub primary: bool,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub hwnd: u64,
    pub title: String,
    pub process_name: String,
    pub pid: u32,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub minimized: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceList {
    pub monitors: Vec<MonitorInfo>,
    pub windows: Vec<WindowInfo>,
    pub mics: Vec<String>,
}

/// Returns true if DWM reports the window as cloaked (hidden UWP app or on another virtual desktop).
pub fn is_window_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    hr.is_ok() && cloaked != 0
}

fn is_tool_window(hwnd: HWND) -> bool {
    let ex = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    (ex & WS_EX_TOOLWINDOW.0) != 0
}

fn monitor_rect_and_primary(hmon: HMONITOR) -> (RECT, bool) {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetMonitorInfoW(hmon, &raw mut info) }.as_bool();
    if ok {
        const MONITORINFOF_PRIMARY: u32 = 1;
        (info.rcMonitor, (info.dwFlags & MONITORINFOF_PRIMARY) != 0)
    } else {
        (RECT::default(), false)
    }
}

pub fn target_origin(target: &crate::wgc::Target) -> (i32, i32) {
    match *target {
        crate::wgc::Target::Monitor { index } => list_monitors()
            .ok()
            .and_then(|ms| ms.into_iter().nth(index))
            .map(|m| (m.left, m.top))
            .unwrap_or((0, 0)),
        crate::wgc::Target::Window { hwnd } => {
            let mut rc = RECT::default();
            if unsafe { GetWindowRect(HWND(hwnd as usize as *mut c_void), &raw mut rc) }.is_ok() {
                (rc.left, rc.top)
            } else {
                (0, 0)
            }
        }
    }
}

pub fn list_monitors() -> Result<Vec<MonitorInfo>, String> {
    let raw = Monitor::enumerate().map_err(|e| format!("Monitor::enumerate failed: {e}"))?;
    let mut out = Vec::with_capacity(raw.len());
    for (idx, m) in raw.into_iter().enumerate() {
        let hmon = HMONITOR(m.as_raw_hmonitor());
        let (rc, primary) = monitor_rect_and_primary(hmon);
        let width = m.width().unwrap_or_else(|_| (rc.right - rc.left).max(0) as u32);
        let height = m.height().unwrap_or_else(|_| (rc.bottom - rc.top).max(0) as u32);
        let refresh_rate = m.refresh_rate().unwrap_or(60);
        let device_name = m.device_name().unwrap_or_else(|_| format!("DISPLAY{}", idx + 1));
        let name = m
            .name()
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| device_name.clone());
        out.push(MonitorInfo {
            index: idx,
            name,
            device_name,
            primary,
            left: rc.left,
            top: rc.top,
            width,
            height,
            refresh_rate,
        });
    }
    Ok(out)
}

pub fn list_windows() -> Result<Vec<WindowInfo>, String> {
    let raw = Window::enumerate().map_err(|e| format!("Window::enumerate failed: {e}"))?;
    let mut out = Vec::with_capacity(raw.len());
    for w in raw {
        let hwnd_ptr = w.as_raw_hwnd();
        let hwnd = HWND(hwnd_ptr);
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            continue;
        }
        if is_window_cloaked(hwnd) || is_tool_window(hwnd) {
            continue;
        }
        let title = match w.title() {
            Ok(t) if !t.trim().is_empty() => t,
            _ => continue,
        };
        let rect = match w.rect() {
            Ok(r) => r,
            Err(_) => continue,
        };
        let minimized = unsafe { IsIconic(hwnd) }.as_bool();
        let width = (rect.right - rect.left).max(0) as u32;
        let height = (rect.bottom - rect.top).max(0) as u32;
        if !minimized && (width == 0 || height == 0) {
            continue;
        }
        let pid = w.process_id().unwrap_or(0);
        let process_name = w.process_name().unwrap_or_default();
        out.push(WindowInfo {
            hwnd: hwnd_ptr as usize as u64,
            title,
            process_name,
            pid,
            left: rect.left,
            top: rect.top,
            width,
            height,
            minimized,
        });
    }
    Ok(out)
}

pub fn list_sources() -> Result<SourceList, String> {
    Ok(SourceList {
        monitors: list_monitors()?,
        windows: list_windows()?,
        mics: crate::audio::list_mics(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_hwnd_is_not_cloaked() {
        assert!(!is_window_cloaked(HWND(std::ptr::null_mut())));
    }

    #[test]
    fn source_list_serializes_camel_case() {
        let list = SourceList {
            monitors: vec![MonitorInfo {
                index: 0,
                name: "Primary".into(),
                device_name: r"\\.\DISPLAY1".into(),
                primary: true,
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
                refresh_rate: 60,
            }],
            windows: vec![WindowInfo {
                hwnd: 42,
                title: "Ariko Bot".into(),
                process_name: "ArikoBot.exe".into(),
                pid: 1234,
                left: 10,
                top: 20,
                width: 1280,
                height: 720,
                minimized: false,
            }],
            mics: vec!["Default Mic".into()],
        };
        let v = serde_json::to_value(&list).expect("serialize");
        assert_eq!(v["monitors"][0]["deviceName"], r"\\.\DISPLAY1");
        assert_eq!(v["monitors"][0]["refreshRate"], 60);
        assert_eq!(v["windows"][0]["processName"], "ArikoBot.exe");
        assert_eq!(v["windows"][0]["hwnd"], 42);
        assert_eq!(v["mics"][0], "Default Mic");
    }

    #[test]
    fn enumerate_monitors_does_not_panic() {
        enable_per_monitor_dpi_v2();
        let monitors = list_monitors().expect("list_monitors");
        for m in monitors {
            assert!(!m.name.is_empty());
        }
    }
}
