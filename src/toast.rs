use std::cell::RefCell;
use std::ffi::c_void;

use crate::config::ToastPosition;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW,
    EndPaint, FillRect, SelectObject, SetBkMode, SetTextColor, SetWindowRgn, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HBRUSH,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, RegisterClassW, SetLayeredWindowAttributes,
    SetTimer, SetWindowPos, ShowWindow, SystemParametersInfoW, HWND_TOPMOST, LWA_ALPHA,
    SPI_GETWORKAREA, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TOAST_TIMER_ID: usize = 100;
const TOAST_DURATION_MS: u32 = 1000;
const TOAST_HEIGHT: i32 = 44;
const TOAST_MIN_WIDTH: i32 = 180;
const TOAST_MAX_WIDTH: i32 = 380;
const TOAST_MARGIN: i32 = 16;

thread_local! {
    static TOAST_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}

pub struct Toast {
    hwnd: HWND,
}

impl Toast {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("RustAudioToastClass");

            let wc = WNDCLASSW {
                lpfnWndProc: Some(toast_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class_name,
                w!(""),
                WS_POPUP,
                0,
                0,
                TOAST_MIN_WIDTH,
                TOAST_HEIGHT,
                None,
                None,
                hinstance,
                None,
            )
            .ok()?;

            // Subtle translucent dark pill (~92% opacity)
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 235, LWA_ALPHA);

            Some(Self { hwnd })
        }
    }

    pub fn show(&self, text: &str, position: ToastPosition) {
        TOAST_TEXT.with(|cell| {
            *cell.borrow_mut() = text.to_string();
        });

        let char_count = text.chars().count() as i32;
        let width = (char_count * 8 + 44).clamp(TOAST_MIN_WIDTH, TOAST_MAX_WIDTH);

        unsafe {
            let mut work_area = RECT::default();
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work_area as *mut RECT as *mut c_void),
                windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );

            let x = match position {
                ToastPosition::TopLeft | ToastPosition::BottomLeft => {
                    work_area.left + TOAST_MARGIN
                }
                ToastPosition::TopCenter | ToastPosition::BottomCenter | ToastPosition::Center => {
                    work_area.left + ((work_area.right - work_area.left) - width) / 2
                }
                ToastPosition::TopRight | ToastPosition::BottomRight => {
                    work_area.right - width - TOAST_MARGIN
                }
            };

            let y = match position {
                ToastPosition::TopLeft | ToastPosition::TopCenter | ToastPosition::TopRight => {
                    work_area.top + TOAST_MARGIN
                }
                ToastPosition::Center => {
                    work_area.top + ((work_area.bottom - work_area.top) - TOAST_HEIGHT) / 2
                }
                ToastPosition::BottomLeft
                | ToastPosition::BottomCenter
                | ToastPosition::BottomRight => work_area.bottom - TOAST_HEIGHT - TOAST_MARGIN,
            };

            let rgn = CreateRoundRectRgn(0, 0, width + 1, TOAST_HEIGHT + 1, 14, 14);
            let _ = SetWindowRgn(self.hwnd, rgn, true);

            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y,
                width,
                TOAST_HEIGHT,
                SWP_NOACTIVATE,
            );
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd, None, true);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);

            let _ = KillTimer(self.hwnd, TOAST_TIMER_ID);
            let _ = SetTimer(self.hwnd, TOAST_TIMER_ID, TOAST_DURATION_MS, None);
        }
    }
}

impl Drop for Toast {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TOAST_TIMER_ID);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == TOAST_TIMER_ID {
                let _ = KillTimer(hwnd, TOAST_TIMER_ID);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);

            let mut rect = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rect);

            // Dark slate background (#18181B)
            let bg: HBRUSH = CreateSolidBrush(COLORREF(0x001B1818));
            let _ = FillRect(hdc, &rect, bg);
            let _ = DeleteObject(bg);

            // Clean white text with Segoe UI
            let font = CreateFontW(
                -14,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                0,
                OUT_DEFAULT_PRECIS.0 as u32,
                0,
                0,
                0,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(hdc, font);
            let _ = SetBkMode(hdc, TRANSPARENT);
            let _ = SetTextColor(hdc, COLORREF(0x00FAFAFA));

            let mut text_rect = rect;
            text_rect.left += 14;
            text_rect.right -= 14;

            TOAST_TEXT.with(|cell| {
                let text = cell.borrow();
                if !text.is_empty() {
                    // Truncate cleanly in Rust instead of using DT_END_ELLIPSIS,
                    // which can modify the text buffer inside DrawTextW.
                    let display = if text.chars().count() > 42 {
                        let truncated: String = text.chars().take(39).collect();
                        format!("{truncated}...")
                    } else {
                        text.clone()
                    };
                    let mut wide: Vec<u16> = display.encode_utf16().collect();
                    let _ = DrawTextW(
                        hdc,
                        &mut wide,
                        &mut text_rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
            });

            let _ = SelectObject(hdc, old_font);
            let _ = DeleteObject(font);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
