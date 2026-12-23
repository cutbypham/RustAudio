#![windows_subsystem = "windows"]

mod audio;
mod icons;
mod toast;
mod tray;

use std::cell::RefCell;
use std::ffi::c_void;

use audio::{
    create_enumerator, get_default_render_device_id, list_render_devices,
    set_default_render_device, AudioDevice, AudioNotificationClient,
};
use icons::TrayIcons;
use toast::Toast;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, IMMNotificationClient};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_F11,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu, TranslateMessage,
    MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_AUDIO_CHANGED: u32 = WM_APP + 2;

const HOTKEY_ID: i32 = 1;

const MENU_DEVICE_BASE: usize = 1000;
const MENU_SWITCH_NEXT: usize = 2001;
const MENU_TOGGLE_NOTIFY: usize = 2002;
const MENU_EXIT: usize = 2003;

struct AppState {
    hwnd: HWND,
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    icons: TrayIcons,
    toast: Option<Toast>,
    devices: Vec<AudioDevice>,
    active_id: Option<String>,
    notifications_enabled: bool,
    taskbar_created_msg: u32,
}

thread_local! {
    static STATE: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn current_device(state: &AppState) -> Option<&AudioDevice> {
    let active = state.active_id.as_deref()?;
    state.devices.iter().find(|d| d.id == active)
}

fn tooltip_for(state: &AppState) -> String {
    match current_device(state) {
        Some(dev) => format!("RustAudio — {}", dev.name),
        None => "RustAudio — No playback device".to_string(),
    }
}

fn refresh_and_update_tray(state: &mut AppState, icon_is_new: bool) {
    state.devices = list_render_devices(&state.enumerator);
    state.active_id = get_default_render_device_id(&state.enumerator);

    let icon = match current_device(state) {
        Some(dev) => state.icons.for_kind(dev.kind),
        None => state.icons.other,
    };
    let tip = tooltip_for(state);

    if icon_is_new {
        tray::add_icon(state.hwnd, WM_TRAY_ICON, icon, &tip);
    } else {
        tray::update_icon(state.hwnd, icon, &tip);
    }
}

fn switch_to_device(state: &mut AppState, device: AudioDevice) {
    if set_default_render_device(&device.id).is_ok() {
        state.active_id = Some(device.id.clone());
        let icon = state.icons.for_kind(device.kind);
        let tip = format!("RustAudio — {}", device.name);
        tray::update_icon(state.hwnd, icon, &tip);

        if state.notifications_enabled {
            if let Some(toast) = &state.toast {
                toast.show(&device.name);
            }
        }
    }
}

fn cycle_next_device(state: &mut AppState) {
    state.devices = list_render_devices(&state.enumerator);
    state.active_id = get_default_render_device_id(&state.enumerator);

    if state.devices.len() < 2 {
        return;
    }

    let current_idx = state
        .active_id
        .as_deref()
        .and_then(|id| state.devices.iter().position(|d| d.id == id))
        .unwrap_or(0);

    let next_idx = (current_idx + 1) % state.devices.len();
    let next_device = state.devices[next_idx].clone();
    switch_to_device(state, next_device);
}

fn show_context_menu(hwnd: HWND) {
    // Snapshot state and drop the RefCell borrow BEFORE calling TrackPopupMenu,
    // because TrackPopupMenu runs a nested modal message loop that can re-enter wnd_proc.
    let snapshot = STATE.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        let state = guard.as_mut()?;
        state.devices = list_render_devices(&state.enumerator);
        state.active_id = get_default_render_device_id(&state.enumerator);
        Some((
            state.devices.clone(),
            state.active_id.clone(),
            state.notifications_enabled,
        ))
    });

    let Some((devices, active_id, notifications_enabled)) = snapshot else {
        return;
    };

    let selected_cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        for (i, dev) in devices.iter().enumerate() {
            let is_active = active_id.as_deref() == Some(dev.id.as_str());
            let flags = MF_STRING | if is_active { MF_CHECKED } else { MF_UNCHECKED };
            let wide: Vec<u16> = dev.name.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = AppendMenuW(menu, flags, MENU_DEVICE_BASE + i, PCWSTR(wide.as_ptr()));
        }

        if !devices.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        }

        let _ = AppendMenuW(menu, MF_STRING, MENU_SWITCH_NEXT, w!("Switch Next (Ctrl+Alt+F11)"));

        let notify_flags = MF_STRING
            | if notifications_enabled {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        let _ = AppendMenuW(menu, notify_flags, MENU_TOGGLE_NOTIFY, w!("Notifications"));

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, w!("Exit"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);

        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0 as usize
    };

    if selected_cmd == 0 {
        return;
    }

    if selected_cmd == MENU_EXIT {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }

    STATE.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };

        if selected_cmd == MENU_SWITCH_NEXT {
            cycle_next_device(state);
        } else if selected_cmd == MENU_TOGGLE_NOTIFY {
            state.notifications_enabled = !state.notifications_enabled;
        } else if selected_cmd >= MENU_DEVICE_BASE {
            let idx = selected_cmd - MENU_DEVICE_BASE;
            if let Some(dev) = devices.get(idx).cloned() {
                switch_to_device(state, dev);
            }
        }
    });
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.taskbar_created_msg))
            .unwrap_or(0)
    });

    if taskbar_created != 0 && msg == taskbar_created {
        STATE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                if let Some(state) = g.as_mut() {
                    refresh_and_update_tray(state, true);
                }
            }
        });
        return LRESULT(0);
    }

    match msg {
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                STATE.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(state) = g.as_mut() {
                            cycle_next_device(state);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_AUDIO_CHANGED => {
            STATE.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(state) = g.as_mut() {
                        refresh_and_update_tray(state, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            match lparam.0 as u32 {
                WM_LBUTTONUP => {
                    STATE.with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut() {
                            if let Some(state) = g.as_mut() {
                                cycle_next_device(state);
                            }
                        }
                    });
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    show_context_menu(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            tray::remove_icon(hwnd);
            let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }

        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name = w!("RustAudioTrayClass");

        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            w!("RustAudio"),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) else {
            CoUninitialize();
            return;
        };

        let Ok(enumerator) = create_enumerator() else {
            let _ = DestroyWindow(hwnd);
            CoUninitialize();
            return;
        };

        let client: IMMNotificationClient = AudioNotificationClient::new(hwnd, WM_AUDIO_CHANGED).into();
        let _ = enumerator.RegisterEndpointNotificationCallback(&client);

        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));

        let mut app_state = AppState {
            hwnd,
            enumerator,
            client,
            icons: TrayIcons::new(),
            toast: Toast::new(),
            devices: Vec::new(),
            active_id: None,
            notifications_enabled: true,
            taskbar_created_msg,
        };

        refresh_and_update_tray(&mut app_state, true);

        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_ID,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            VK_F11.0 as u32,
        );

        STATE.with(|cell| {
            *cell.borrow_mut() = Some(app_state);
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(std::ptr::null_mut::<c_void>()), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Unregister COM notification client cleanly before tearing down COM
        STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().take() {
                let _ = state
                    .enumerator
                    .UnregisterEndpointNotificationCallback(&state.client);
            }
        });

        CoUninitialize();
    }
}
