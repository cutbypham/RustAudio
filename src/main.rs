#![windows_subsystem = "windows"]

mod audio;
mod config;
mod icons;
mod toast;
mod tray;
mod updater;

use std::cell::RefCell;
use std::ffi::c_void;

use audio::{
    create_enumerator, get_default_render_device_id, list_render_devices,
    set_default_render_device, AudioDevice, AudioNotificationClient,
};
use config::{config_path, parse_hotkey, Config, ToastPosition};
use icons::TrayIcons;
use toast::Toast;
use updater::{CURRENT_VERSION, ReleaseInfo};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, IMMNotificationClient};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu, TranslateMessage,
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MB_YESNO, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CONTEXTMENU, WM_DESTROY,
    WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

const WM_TRAY_ICON: u32 = WM_APP + 1;
const WM_AUDIO_CHANGED: u32 = WM_APP + 2;
const WM_UPDATE_CHECK_DONE: u32 = WM_APP + 3;
const WM_UPDATE_INSTALL_DONE: u32 = WM_APP + 4;

const HOTKEY_ID: i32 = 1;

const MENU_DEVICE_BASE: usize = 1000;
const MENU_POS_BASE: usize = 1500;
const MENU_SWITCH_NEXT: usize = 2001;
const MENU_TOGGLE_NOTIFY: usize = 2002;
const MENU_OPEN_CONFIG: usize = 2003;
const MENU_RELOAD_CONFIG: usize = 2004;
const MENU_CHECK_UPDATE: usize = 2005;
const MENU_EXIT: usize = 2006;

fn register_configured_hotkey(hwnd: HWND, hotkey: &str) -> Result<(), String> {
    let (mods, vk) =
        parse_hotkey(hotkey).ok_or_else(|| format!("Invalid hotkey format: \"{hotkey}\""))?;
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        RegisterHotKey(hwnd, HOTKEY_ID, mods, vk)
            .map_err(|_| format!("Could not register \"{hotkey}\" (may be used by another app)."))
    }
}

fn open_config_file() {
    let path = config_path();
    if !path.exists() {
        Config::default().save();
    }
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
}

struct UpdateCheckResult {
    manual: bool,
    result: Result<Option<ReleaseInfo>, String>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn spawn_update_check(hwnd: HWND, manual: bool, delay_secs: u64) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        if delay_secs > 0 {
            std::thread::sleep(std::time::Duration::from_secs(delay_secs));
        }
        let result = updater::check_latest_release();
        let payload = Box::new(UpdateCheckResult { manual, result });
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut c_void),
                WM_UPDATE_CHECK_DONE,
                WPARAM(0),
                LPARAM(Box::into_raw(payload) as isize),
            );
        }
    });
}

fn spawn_update_install(hwnd: HWND, info: ReleaseInfo) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let result = updater::download_and_install(&info);
        let payload = Box::new(result);
        unsafe {
            let _ = PostMessageW(
                HWND(hwnd_raw as *mut c_void),
                WM_UPDATE_INSTALL_DONE,
                WPARAM(0),
                LPARAM(Box::into_raw(payload) as isize),
            );
        }
    });
}

struct AppState {
    hwnd: HWND,
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    icons: TrayIcons,
    toast: Option<Toast>,
    config: Config,
    devices: Vec<AudioDevice>,
    active_id: Option<String>,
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

        if state.config.notifications {
            if let Some(toast) = &state.toast {
                toast.show(&device.name, state.config.toast_position);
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
            state.config.clone(),
        ))
    });

    let Some((devices, active_id, config)) = snapshot else {
        return;
    };

    let selected_cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        for (i, dev) in devices.iter().enumerate() {
            let is_active = active_id.as_deref() == Some(dev.id.as_str());
            let flags = MF_STRING | if is_active { MF_CHECKED } else { MF_UNCHECKED };
            let wide_name = wide(&dev.name);
            let _ = AppendMenuW(menu, flags, MENU_DEVICE_BASE + i, PCWSTR(wide_name.as_ptr()));
        }

        if !devices.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        }

        let switch_label = wide(&format!("Switch Next ({})", config.hotkey));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_SWITCH_NEXT,
            PCWSTR(switch_label.as_ptr()),
        );

        let notify_flags = MF_STRING
            | if config.notifications {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        let _ = AppendMenuW(menu, notify_flags, MENU_TOGGLE_NOTIFY, w!("Notifications"));

        if let Ok(pos_menu) = CreatePopupMenu() {
            for (i, pos) in ToastPosition::ALL.iter().enumerate() {
                let flags = MF_STRING
                    | if config.toast_position == *pos {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                let label = wide(pos.label());
                let _ = AppendMenuW(pos_menu, flags, MENU_POS_BASE + i, PCWSTR(label.as_ptr()));
            }
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                pos_menu.0 as usize,
                w!("Notification Position"),
            );
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN_CONFIG, w!("Open Config (Shortcut)"));
        let _ = AppendMenuW(menu, MF_STRING, MENU_RELOAD_CONFIG, w!("Reload Config"));

        let update_label = wide(&format!("Check for Updates (v{CURRENT_VERSION})"));
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            MENU_CHECK_UPDATE,
            PCWSTR(update_label.as_ptr()),
        );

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

    if selected_cmd == MENU_OPEN_CONFIG {
        open_config_file();
        return;
    }

    if selected_cmd == MENU_RELOAD_CONFIG {
        let new_cfg = Config::load();
        let hk_result = register_configured_hotkey(hwnd, &new_cfg.hotkey);
        STATE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                if let Some(state) = g.as_mut() {
                    state.config = new_cfg.clone();
                    if let (Ok(()), Some(toast)) = (&hk_result, &state.toast) {
                        toast.show(
                            &format!("Reloaded: {}", new_cfg.hotkey),
                            new_cfg.toast_position,
                        );
                    }
                }
            }
        });
        if let Err(err) = hk_result {
            let msg = wide(&err);
            let title = wide("RustAudio Config");
            unsafe {
                let _ = MessageBoxW(
                    hwnd,
                    PCWSTR(msg.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
        return;
    }

    if selected_cmd == MENU_CHECK_UPDATE {
        STATE.with(|cell| {
            if let Ok(g) = cell.try_borrow() {
                if let Some(state) = g.as_ref() {
                    if let Some(toast) = &state.toast {
                        toast.show("Checking for updates...", state.config.toast_position);
                    }
                }
            }
        });
        spawn_update_check(hwnd, true, 0);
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
            state.config.notifications = !state.config.notifications;
            state.config.save();
        } else if selected_cmd >= MENU_POS_BASE && selected_cmd < MENU_POS_BASE + ToastPosition::ALL.len() {
            let pos = ToastPosition::ALL[selected_cmd - MENU_POS_BASE];
            state.config.toast_position = pos;
            state.config.save();
            if let Some(toast) = &state.toast {
                toast.show(&format!("Toast: {}", pos.label()), pos);
            }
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
        WM_UPDATE_CHECK_DONE => {
            let payload = Box::from_raw(lparam.0 as *mut UpdateCheckResult);
            match payload.result {
                Ok(Some(info)) => {
                    let msg_text = wide(&format!(
                        "RustAudio {} is available (you have v{}).\n\nDownload and install now?",
                        info.version, CURRENT_VERSION
                    ));
                    let title = wide("RustAudio Update");
                    let answer = MessageBoxW(
                        hwnd,
                        PCWSTR(msg_text.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        MB_YESNO | MB_ICONINFORMATION,
                    );
                    if answer == IDYES {
                        STATE.with(|cell| {
                            if let Ok(g) = cell.try_borrow() {
                                if let Some(state) = g.as_ref() {
                                    if let Some(toast) = &state.toast {
                                        toast.show(
                                            "Downloading update...",
                                            state.config.toast_position,
                                        );
                                    }
                                }
                            }
                        });
                        spawn_update_install(hwnd, info);
                    }
                }
                Ok(None) => {
                    if payload.manual {
                        let msg_text = wide(&format!(
                            "You're on the latest version (v{CURRENT_VERSION})."
                        ));
                        let title = wide("RustAudio");
                        let _ = MessageBoxW(
                            hwnd,
                            PCWSTR(msg_text.as_ptr()),
                            PCWSTR(title.as_ptr()),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                }
                Err(err) => {
                    if payload.manual {
                        let msg_text = wide(&format!("Update check failed:\n{err}"));
                        let title = wide("RustAudio");
                        let _ = MessageBoxW(
                            hwnd,
                            PCWSTR(msg_text.as_ptr()),
                            PCWSTR(title.as_ptr()),
                            MB_OK | MB_ICONERROR,
                        );
                    }
                }
            }
            LRESULT(0)
        }
        WM_UPDATE_INSTALL_DONE => {
            let payload = Box::from_raw(lparam.0 as *mut Result<(), String>);
            match *payload {
                Ok(()) => {
                    let _ = DestroyWindow(hwnd);
                }
                Err(err) => {
                    let msg_text = wide(&format!("Failed to install update:\n{err}"));
                    let title = wide("RustAudio Update");
                    let _ = MessageBoxW(
                        hwnd,
                        PCWSTR(msg_text.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        MB_OK | MB_ICONERROR,
                    );
                }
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

        let config = Config::load();
        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));

        let mut app_state = AppState {
            hwnd,
            enumerator,
            client,
            icons: TrayIcons::new(),
            toast: Toast::new(),
            config: config.clone(),
            devices: Vec::new(),
            active_id: None,
            taskbar_created_msg,
        };

        refresh_and_update_tray(&mut app_state, true);

        let _ = register_configured_hotkey(hwnd, &config.hotkey);

        STATE.with(|cell| {
            *cell.borrow_mut() = Some(app_state);
        });

        // Silent background update check shortly after launch
        spawn_update_check(hwnd, false, 3);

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
