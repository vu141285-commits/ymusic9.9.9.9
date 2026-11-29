//! Exports the ffmpeg-build checkout's packed ffmpeg as `YM_FFMPEG_BIN`, the binary a dev build
//! runs when none sits beside the executable.

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=FFMPEG_BUILD_DIR");
    let Ok(ffmpeg_build) = std::env::var("FFMPEG_BUILD_DIR") else { return };
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let arch = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") { "arm64" } else { "x86_64" };
    let platform = match target_os.as_str() {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    };
    let out_arch = PathBuf::from(ffmpeg_build).join("out").join(format!("{platform}-{arch}"));
    let exe_name = if target_os == "windows" { "ffmpeg.exe" } else { "ffmpeg" };
    let bin_dir = out_arch.join("bin");
    let pack_dir = out_arch.join("pack");
    println!("cargo:rerun-if-changed={}", bin_dir.display());
    println!("cargo:rerun-if-changed={}", pack_dir.display());
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let tools_win = manifest_dir.join("../../tools/windows").join(exe_name);
    let binary = [bin_dir.join(exe_name), tools_win, pack_dir.join(exe_name)]
        .into_iter()
        .find(|p| p.is_file());
    if let Some(binary) = binary {
        println!("cargo:rustc-env=YM_FFMPEG_BIN={}", binary.display());
    }
}
