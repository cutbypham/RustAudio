use std::fs;
use std::path::PathBuf;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_DELETE,
    VK_DOWN, VK_END, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_NEXT, VK_NUMPAD0, VK_PRIOR,
    VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastPosition {
    TopLeft,
    TopCenter,
    TopRight,
    Center,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl ToastPosition {
    pub const ALL: [ToastPosition; 7] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::Center,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopCenter => "top-center",
            Self::TopRight => "top-right",
            Self::Center => "center",
            Self::BottomLeft => "bottom-left",
            Self::BottomCenter => "bottom-center",
            Self::BottomRight => "bottom-right",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::TopCenter => "Top Center",
            Self::TopRight => "Top Right",
            Self::Center => "Center",
            Self::BottomLeft => "Bottom Left",
            Self::BottomCenter => "Bottom Center",
            Self::BottomRight => "Bottom Right",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().replace('_', "-").as_str() {
            "top-left" | "tl" => Some(Self::TopLeft),
            "top-center" | "top-middle" | "tc" => Some(Self::TopCenter),
            "top-right" | "tr" => Some(Self::TopRight),
            "center" | "middle" | "c" => Some(Self::Center),
            "bottom-left" | "bl" => Some(Self::BottomLeft),
            "bottom-center" | "bottom-middle" | "bc" => Some(Self::BottomCenter),
            "bottom-right" | "br" => Some(Self::BottomRight),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub hotkey: String,
    pub notifications: bool,
    pub toast_position: ToastPosition,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Alt+F11".to_string(),
            notifications: true,
            toast_position: ToastPosition::BottomRight,
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("RustAudio").join("config.ini")
}

impl Config {
    pub fn load() -> Self {
        let path = config_path();
        if !path.exists() {
            let cfg = Self::default();
            cfg.save();
            return cfg;
        }

        let Ok(contents) = fs::read_to_string(&path) else {
            return Self::default();
        };

        let mut cfg = Self::default();
        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().to_lowercase();
            let val = val.trim();
            match key.as_str() {
                "hotkey" | "shortcut" => {
                    if !val.is_empty() {
                        cfg.hotkey = val.to_string();
                    }
                }
                "notifications" | "notify" => {
                    cfg.notifications = matches!(
                        val.to_lowercase().as_str(),
                        "true" | "1" | "yes" | "on"
                    );
                }
                "toast_position" | "notification_position" | "position" => {
                    if let Some(pos) = ToastPosition::from_str(val) {
                        cfg.toast_position = pos;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self) {
        let path = config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let body = format!(
            "# RustAudio Configuration\r\n\
             # Right-click the tray icon -> Reload Config after editing.\r\n\
             \r\n\
             # Examples: Ctrl+Alt+F11, Ctrl+Shift+A, Alt+S, Win+Alt+Space\r\n\
             hotkey={}\r\n\
             \r\n\
             # Show 1-second toast when switching output (true / false)\r\n\
             notifications={}\r\n\
             \r\n\
             # Options: top-left, top-center, top-right, center, bottom-left, bottom-center, bottom-right\r\n\
             toast_position={}\r\n",
            self.hotkey,
            self.notifications,
            self.toast_position.as_str(),
        );
        let _ = fs::write(path, body);
    }
}

/// Parses a shortcut string like "Ctrl+Alt+F11" into Win32 RegisterHotKey modifiers and virtual key.
pub fn parse_hotkey(spec: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for raw_part in spec.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" | "meta" => mods |= MOD_WIN,
            other => {
                vk = Some(parse_vk(other)?);
            }
        }
    }

    Some((mods, vk?))
}

fn parse_vk(key: &str) -> Option<u32> {
    if key.len() == 1 {
        let ch = key.as_bytes()[0].to_ascii_uppercase();
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            return Some(ch as u32);
        }
    }

    if let Some(num) = key.strip_prefix('f') {
        if let Ok(n) = num.parse::<u32>() {
            if (1..=24).contains(&n) {
                return Some(VK_F1.0 as u32 + (n - 1));
            }
        }
    }

    if let Some(num) = key.strip_prefix("num") {
        if let Ok(n) = num.parse::<u32>() {
            if n <= 9 {
                return Some(VK_NUMPAD0.0 as u32 + n);
            }
        }
    }

    match key {
        "space" => Some(VK_SPACE.0 as u32),
        "tab" => Some(VK_TAB.0 as u32),
        "home" => Some(VK_HOME.0 as u32),
        "end" => Some(VK_END.0 as u32),
        "ins" | "insert" => Some(VK_INSERT.0 as u32),
        "del" | "delete" => Some(VK_DELETE.0 as u32),
        "pgup" | "pageup" => Some(VK_PRIOR.0 as u32),
        "pgdn" | "pagedown" => Some(VK_NEXT.0 as u32),
        "up" => Some(VK_UP.0 as u32),
        "down" => Some(VK_DOWN.0 as u32),
        "left" => Some(VK_LEFT.0 as u32),
        "right" => Some(VK_RIGHT.0 as u32),
        _ => None,
    }
}
