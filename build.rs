use std::path::PathBuf;
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(output) = Command::new("where.exe").arg("rc.exe").output() {
        if output.status.success() {
            if let Some(line) = String::from_utf8_lossy(&output.stdout).lines().next() {
                let p = PathBuf::from(line.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }

    let kits_dir = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits_dir) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|d| d.path().join("x64").join("rc.exe")))
            .filter(|p| p.exists())
            .collect();
        versions.sort();
        return versions.pop();
    }

    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/rustaudio.ico");
    println!("cargo:rerun-if-changed=assets/rustaudio.rc");

    #[cfg(target_os = "windows")]
    {
        if let Some(rc) = find_rc_exe() {
            let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
            let res_path = out_dir.join("rustaudio.res");
            let status = Command::new(rc)
                .args([
                    "/nologo",
                    "/fo",
                    &res_path.to_string_lossy(),
                    "assets/rustaudio.rc",
                ])
                .status();

            if let Ok(st) = status {
                if st.success() {
                    println!("cargo:rustc-link-arg-bins={}", res_path.display());
                } else {
                    println!("cargo:warning=rc.exe failed to compile assets/rustaudio.rc");
                }
            }
        } else {
            println!("cargo:warning=rc.exe not found; executable will have default icon");
        }
    }
}
