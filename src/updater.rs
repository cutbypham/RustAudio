use std::ffi::c_void;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

use windows::core::{w, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_HOST: &str = "api.github.com";
const LATEST_RELEASE_PATH: &str = "/repos/cutbypham/RustAudio/releases/latest";

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    pub exe_url: Option<String>,
    pub setup_url: Option<String>,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn parse_version(v: &str) -> Vec<u32> {
    v.trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().unwrap_or(0)
        })
        .collect()
}

pub fn is_newer(remote: &str, current: &str) -> bool {
    let r = parse_version(remote);
    let c = parse_version(current);
    let len = r.len().max(c.len());
    for i in 0..len {
        let rv = r.get(i).copied().unwrap_or(0);
        let cv = c.get(i).copied().unwrap_or(0);
        if rv != cv {
            return rv > cv;
        }
    }
    false
}

fn parse_https_url(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    Some((host.to_string(), path.to_string()))
}

fn https_get(host: &str, path: &str, accept: &str) -> Result<Vec<u8>, String> {
    let user_agent = to_wide(&format!("RustAudio/{CURRENT_VERSION}"));
    let host_w = to_wide(host);
    let path_w = to_wide(path);
    let accept_w = to_wide(accept);
    let accept_arr = [PCWSTR(accept_w.as_ptr()), PCWSTR::null()];

    unsafe {
        let session = WinHttpOpen(
            PCWSTR(user_agent.as_ptr()),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }

        let connect = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        if connect.is_null() {
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpConnect failed".to_string());
        }

        let request = WinHttpOpenRequest(
            connect,
            w!("GET"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            accept_arr.as_ptr(),
            WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0),
        );
        if request.is_null() {
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err("WinHttpOpenRequest failed".to_string());
        }

        let send_ok = WinHttpSendRequest(request, None, None, 0, 0, 0);
        let recv_ok = send_ok.is_ok() && WinHttpReceiveResponse(request, std::ptr::null_mut()).is_ok();

        if !recv_ok {
            let _ = WinHttpCloseHandle(request);
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err("Network request failed".to_string());
        }

        let mut status_code: u32 = 0;
        let mut status_len: u32 = std::mem::size_of::<u32>() as u32;
        let status_ok = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status_code as *mut u32 as *mut c_void),
            &mut status_len,
            std::ptr::null_mut(),
        );
        if status_ok.is_err() || status_code != 200 {
            let _ = WinHttpCloseHandle(request);
            let _ = WinHttpCloseHandle(connect);
            let _ = WinHttpCloseHandle(session);
            return Err(format!("HTTP request failed with status {status_code}"));
        }

        let mut body = Vec::new();
        loop {
            let mut available: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut available).is_err() || available == 0 {
                break;
            }
            let mut buf = vec![0u8; available as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(request, buf.as_mut_ptr() as *mut c_void, available, &mut read)
                .is_err()
                || read == 0
            {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
        }

        let _ = WinHttpCloseHandle(request);
        let _ = WinHttpCloseHandle(connect);
        let _ = WinHttpCloseHandle(session);
        Ok(body)
    }
}

fn find_json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    '"' | '\\' | '/' => out.push(esc),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    _ => out.push(esc),
                }
            }
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

fn find_asset_url(json: &str, asset_name_lower: &str) -> Option<String> {
    let mut search_from = 0;
    while let Some(rel_idx) = json[search_from..].find("\"browser_download_url\"") {
        let abs_idx = search_from + rel_idx;
        if let Some(url) = find_json_string(&json[abs_idx..], "browser_download_url") {
            let lower = url.to_lowercase();
            if lower.ends_with(asset_name_lower) {
                return Some(url);
            }
        }
        search_from = abs_idx + 22;
    }
    None
}

pub fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let bytes = https_get(
        GITHUB_HOST,
        LATEST_RELEASE_PATH,
        "application/vnd.github+json",
    )?;
    let json = String::from_utf8_lossy(&bytes);

    let Some(tag_name) = find_json_string(&json, "tag_name") else {
        return Err("No published release found yet.".to_string());
    };

    if !is_newer(&tag_name, CURRENT_VERSION) {
        return Ok(None);
    }

    let info = ReleaseInfo {
        version: tag_name,
        exe_url: find_asset_url(&json, "/rustaudio.exe"),
        setup_url: find_asset_url(&json, "/rustaudio-setup.exe"),
    };
    Ok(Some(info))
}

fn download_to_path(url: &str, dest: &PathBuf) -> Result<(), String> {
    let (host, path) =
        parse_https_url(url).ok_or_else(|| "Unsupported download URL.".to_string())?;
    let bytes = https_get(&host, &path, "application/octet-stream")?;
    if bytes.is_empty() {
        return Err("Downloaded file was empty.".to_string());
    }
    let mut file = File::create(dest).map_err(|e| format!("Failed to save update: {e}"))?;
    file.write_all(&bytes)
        .map_err(|e| format!("Failed to write update: {e}"))?;
    Ok(())
}

/// Downloads the new binary or installer and spawns a detached helper to apply it after exit.
pub fn download_and_install(info: &ReleaseInfo) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let temp_dir = std::env::temp_dir();

    if let Some(exe_url) = &info.exe_url {
        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Cannot locate current executable: {e}"))?;
        let new_exe = temp_dir.join("RustAudio.exe.new");
        download_to_path(exe_url, &new_exe)?;

        let script_path = temp_dir.join("rustaudio_update.cmd");
        let script = format!(
            "@echo off\r\n\
             timeout /t 1 /nobreak >nul\r\n\
             move /y \"{}\" \"{}\" >nul\r\n\
             start \"\" \"{}\"\r\n\
             del \"%~f0\" >nul 2>&1\r\n",
            new_exe.display(),
            current_exe.display(),
            current_exe.display()
        );
        std::fs::write(&script_path, script)
            .map_err(|e| format!("Failed to prepare updater script: {e}"))?;

        Command::new("cmd.exe")
            .args(["/C", &script_path.to_string_lossy()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to launch updater: {e}"))?;

        return Ok(());
    }

    if let Some(setup_url) = &info.setup_url {
        let installer_path = temp_dir.join("RustAudio-Setup.exe");
        download_to_path(setup_url, &installer_path)?;

        Command::new(&installer_path)
            .args(["/SILENT", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
            .spawn()
            .map_err(|e| format!("Failed to launch installer: {e}"))?;

        return Ok(());
    }

    Err("Release does not contain a RustAudio binary or installer.".to_string())
}
