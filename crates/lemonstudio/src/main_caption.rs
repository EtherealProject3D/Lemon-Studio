// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Extends the main client area into the caption while retaining the system frame.

use std::cell::Cell;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

thread_local! {
    // Lemon Studio has one main frame per UI thread. Keep the displaced procedure for forwarding.
    static CAPTION: Cell<Option<Caption>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct Caption {
    window: usize,
    previous: WNDPROC,
    maximize: Option<[i32; 4]>,
    pressed: bool,
}

pub fn attach(hwnd: HWND) -> bool {
    unsafe {
        let previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, window_proc as *const () as isize);
        if previous == 0 {
            return false;
        }
        let previous = std::mem::transmute::<isize, WNDPROC>(previous);
        CAPTION.set(Some(Caption { window: hwnd as usize, previous, maximize: None, pressed: false }));
        if SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) == 0 {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, previous.unwrap() as *const () as isize);
            CAPTION.set(None);
            return false;
        }
    }
    true
}

pub fn update(window: &winit::window::Window, button: Option<os_ui::Rect>, scale: f32) {
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    if let Some(mut state) = CAPTION.get().filter(|s| s.window == handle.hwnd.get() as usize) {
        let px = |v: f32| (v * scale).round() as i32;
        state.maximize = button.map(|b| [px(b.x), px(b.y), px(b.right()), px(b.bottom())]);
        CAPTION.set(Some(state));
    }
}

fn point(lp: LPARAM) -> POINT {
    POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 }
}

fn contains(rect: Option<[i32; 4]>, p: POINT) -> bool {
    rect.is_some_and(|[l, t, r, b]| p.x >= l && p.x < r && p.y >= t && p.y < b)
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(mut state) = CAPTION.get().filter(|s| s.window == hwnd as usize) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_NCCALCSIZE if wp != 0 => {
                let params = lp as *mut NCCALCSIZE_PARAMS;
                let proposed: RECT = (*params).rgrc[0];
                let result = CallWindowProcW(state.previous, hwnd, msg, wp, lp);
                let client = &mut (*params).rgrc[0];
                // Retain the resize frame and maximized work-area inset, reclaiming only the caption's height.
                client.top = proposed.top + (client.left - proposed.left).max(0);
                return result;
            }
            WM_NCHITTEST => {
                let mut p = point(lp);
                ScreenToClient(hwnd, &mut p);
                if contains(state.maximize, p) {
                    return HTMAXBUTTON as LRESULT;
                }
                let result = CallWindowProcW(state.previous, hwnd, msg, wp, lp);
                // Keep system sizing borders. All former caption pixels in the client belong to the toolbar.
                if matches!(result as u32, HTCAPTION | HTSYSMENU | HTMINBUTTON | HTMAXBUTTON | HTCLOSE) {
                    return HTCLIENT as LRESULT;
                }
                return result;
            }
            WM_NCLBUTTONDOWN if wp == HTMAXBUTTON as usize => {
                state.pressed = true;
                CAPTION.set(Some(state));
                SetCapture(hwnd);
                return 0;
            }
            WM_LBUTTONUP if state.pressed => {
                state.pressed = false;
                CAPTION.set(Some(state));
                let inside = contains(state.maximize, point(lp));
                ReleaseCapture();
                if inside {
                    let command = if IsZoomed(hwnd) != 0 { SC_RESTORE } else { SC_MAXIMIZE };
                    PostMessageW(hwnd, WM_SYSCOMMAND, command as WPARAM, 0);
                }
                return 0;
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                state.pressed = false;
                CAPTION.set(Some(state));
            }
            WM_NCDESTROY => CAPTION.set(None),
            _ => {}
        }
        CallWindowProcW(state.previous, hwnd, msg, wp, lp)
    }
}
