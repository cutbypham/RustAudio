use crate::audio::DeviceKind;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};

const SIZE: i32 = 16;

pub struct TrayIcons {
    pub headphones: HICON,
    pub speakers: HICON,
    pub display: HICON,
    pub other: HICON,
}

impl TrayIcons {
    pub fn new() -> Self {
        Self {
            headphones: create_icon(DeviceKind::Headphones),
            speakers: create_icon(DeviceKind::Speakers),
            display: create_icon(DeviceKind::Display),
            other: create_icon(DeviceKind::Other),
        }
    }

    pub fn for_kind(&self, kind: DeviceKind) -> HICON {
        match kind {
            DeviceKind::Headphones => self.headphones,
            DeviceKind::Speakers => self.speakers,
            DeviceKind::Display => self.display,
            DeviceKind::Other => self.other,
        }
    }
}

impl Drop for TrayIcons {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.headphones);
            let _ = DestroyIcon(self.speakers);
            let _ = DestroyIcon(self.display);
            let _ = DestroyIcon(self.other);
        }
    }
}

fn bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn draw_pixel(buf: &mut [u32], x: i32, y: i32, color: u32) {
    if x >= 0 && x < SIZE && y >= 0 && y < SIZE {
        buf[(y * SIZE + x) as usize] = color;
    }
}

fn draw_rect(buf: &mut [u32], x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            draw_pixel(buf, x, y, color);
        }
    }
}

fn draw_headphones(buf: &mut [u32]) {
    let fg = bgra(56, 189, 248, 255); // bright cyan
    let accent = bgra(186, 230, 253, 255);

    // Headband arc
    for x in 3..=12 {
        let dx = x as f32 - 7.5;
        let y = (2.0 + (dx * dx) * 0.14).round() as i32;
        draw_pixel(buf, x, y, fg);
        draw_pixel(buf, x, y + 1, fg);
    }
    // Side arms
    draw_rect(buf, 2, 5, 3, 9, fg);
    draw_rect(buf, 12, 5, 13, 9, fg);
    // Ear cups
    draw_rect(buf, 1, 8, 4, 13, fg);
    draw_rect(buf, 11, 8, 14, 13, fg);
    draw_rect(buf, 2, 9, 3, 12, accent);
    draw_rect(buf, 12, 9, 13, 12, accent);
}

fn draw_speakers(buf: &mut [u32]) {
    let fg = bgra(74, 222, 128, 255); // crisp green
    let wave = bgra(187, 247, 208, 255);

    // Speaker body
    draw_rect(buf, 2, 5, 4, 10, fg);
    // Speaker cone
    for i in 0..4 {
        let x = 5 + i;
        draw_rect(buf, x, 5 - i, x, 10 + i, fg);
    }
    // Sound waves
    draw_rect(buf, 11, 5, 11, 10, wave);
    draw_pixel(buf, 10, 4, wave);
    draw_pixel(buf, 10, 11, wave);

    draw_rect(buf, 14, 4, 14, 11, wave);
    draw_pixel(buf, 13, 3, wave);
    draw_pixel(buf, 13, 12, wave);
}

fn draw_display(buf: &mut [u32]) {
    let fg = bgra(251, 191, 36, 255); // warm amber
    let screen = bgra(30, 41, 59, 255);

    // Outer frame
    draw_rect(buf, 1, 2, 14, 10, fg);
    // Inner screen
    draw_rect(buf, 2, 3, 13, 9, screen);
    // Tiny speaker dot inside display
    draw_rect(buf, 6, 5, 7, 7, fg);
    draw_pixel(buf, 9, 5, fg);
    draw_pixel(buf, 9, 7, fg);
    // Stand
    draw_rect(buf, 7, 11, 8, 12, fg);
    draw_rect(buf, 4, 13, 11, 14, fg);
}

fn draw_other(buf: &mut [u32]) {
    let fg = bgra(249, 115, 22, 255); // Rust orange
    // Clean circle badge
    for y in 2..=13 {
        for x in 2..=13 {
            let dx = x as f32 - 7.5;
            let dy = y as f32 - 7.5;
            let d = dx * dx + dy * dy;
            if d <= 32.0 && d >= 16.0 {
                draw_pixel(buf, x, y, fg);
            }
        }
    }
    draw_rect(buf, 6, 6, 9, 9, fg);
}

fn create_icon(kind: DeviceKind) -> HICON {
    let mut pixels = vec![0u32; (SIZE * SIZE) as usize];
    match kind {
        DeviceKind::Headphones => draw_headphones(&mut pixels),
        DeviceKind::Speakers => draw_speakers(&mut pixels),
        DeviceKind::Display => draw_display(&mut pixels),
        DeviceKind::Other => draw_other(&mut pixels),
    }

    // All-zero AND mask (per-pixel alpha in BGRA bitmap handles transparency)
    let mask = vec![0u8; ((SIZE * SIZE) / 8) as usize];

    unsafe {
        let color_bmp = CreateBitmap(
            SIZE,
            SIZE,
            1,
            32,
            Some(pixels.as_ptr() as *const core::ffi::c_void),
        );
        let mask_bmp = CreateBitmap(
            SIZE,
            SIZE,
            1,
            1,
            Some(mask.as_ptr() as *const core::ffi::c_void),
        );

        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };

        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        icon
    }
}
