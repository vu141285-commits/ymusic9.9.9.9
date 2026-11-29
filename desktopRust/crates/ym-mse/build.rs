//! Builds YMusicV4's `:mse` C host (MSE over ffmpeg, the audio DAC, video decode + presenters)
//! against the shared libav in `$FFMPEG_BUILD_DIR/out/<slug>`. Exports the lib dir as
//! `DEP_MSEHOST_FFMPEG_LIB` so executables can add it as an rpath.

use std::path::PathBuf;

const COMMON_C: &[&str] = &[
    "mse_host.c",
    "mse_ffmpeg.c",
    "mse_caps.c",
    "mse_vt.c",
    "audio_fx.c",
    "vpresent.c",
    "vpresent_cpu.c",
    "vpipe.c",
    "file_av.c",
];
const APPLE_C: &[&str] = &["mse_vt_blit.c", "vpresent_vt.c", "vpipe_hw_vt.c", "vt_overlay_none.c"];
// libpulse-simple is dlopen'd by aq_pulse.c; only its headers are needed at build time.
// mse_hwdev_vk.c and vpresent_frames.c take the Vulkan headers (libvulkan-dev).
const LINUX_C: &[&str] = &["aq_pulse.c", "mse_hwdev.c", "mse_hwdev_vk.c", "vpipe_hw_linux.c", "vpresent_frames.c"];
const WINDOWS_C: &[&str] = &["mse_d3d11.c", "mse_d3d11_dec.c", "vpresent_d3d11.c", "vpipe_hw_d3d11.c", "aq_winmm.c"];
// d3dcompiler compiles the NV12 shader at runtime, dxguid has the IID_* symbols, winmm is waveOut*.
const WINDOWS_LIBS: &[&str] = &["d3d11", "dxgi", "d3dcompiler", "dxguid", "winmm"];
const APPLE_OBJC: &[&str] = &["mse_vt_layer.m", "mse_vt_dec.m"];
const APPLE_FRAMEWORKS: &[&str] = &[
    "AudioToolbox",
    "CoreAudio",
    "VideoToolbox",
    "CoreMedia",
    "CoreFoundation",
    "CoreVideo",
    "AVFoundation",
    "QuartzCore",
];
const LIBAV: &[&str] = &["avformat", "avcodec", "swscale", "swresample", "avutil"];

fn main() {
    println!("cargo:rerun-if-env-changed=YMUSIC_V4_DIR");
    println!("cargo:rerun-if-env-changed=FFMPEG_BUILD_DIR");
    let v4 = PathBuf::from(std::env::var("YMUSIC_V4_DIR").expect("YMUSIC_V4_DIR (set in .cargo/config.toml)"));
    let native = v4.join("mse/native");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let arch = if target_arch == "aarch64" { "arm64" } else { "x86_64" };
    let slug = match target_os.as_str() {
        "macos" => format!("macos-{arch}"),
        "linux" => format!("linux-{arch}"),
        "windows" => format!("windows-{arch}"),
        other => panic!("ym-mse builds for macOS, Linux and Windows only, not {other}"),
    };
    let apple = target_os == "macos";
    let windows = target_os == "windows";
    let ffmpeg_build =
        PathBuf::from(std::env::var("FFMPEG_BUILD_DIR").expect("FFMPEG_BUILD_DIR (set in .cargo/config.toml)"));
    let mut candidates = vec![
        ffmpeg_build.join("out").join(&slug),
        ffmpeg_build.join("out").join("windows-x86_64"),
        ffmpeg_build.join("out").join("windows-x64"),
        ffmpeg_build.join("out").join("windows"),
        ffmpeg_build.join(&slug),
        ffmpeg_build.join("pack"),
        ffmpeg_build.clone(),
    ];
    if let Some(parent) = v4.parent() {
        candidates.push(parent.join("out").join(&slug));
        candidates.push(parent.join("out").join("windows-x86_64"));
        for sibling_name in ["ffmpeg-build", "ffmpeg ymusic", "ffmpeg", "ffmpeg-windows"] {
            let sibling = parent.join(sibling_name);
            candidates.push(sibling.join("out").join(&slug));
            candidates.push(sibling.join("out").join("windows-x86_64"));
            candidates.push(sibling.join("out").join("windows-x64"));
            candidates.push(sibling.join("out").join("windows"));
            candidates.push(sibling.join(&slug));
            candidates.push(sibling.join("pack"));
            candidates.push(sibling);
        }
        if let Some(grandparent) = parent.parent() {
            for sibling_name in ["ffmpeg-build", "ffmpeg ymusic"] {
                let sibling = grandparent.join(sibling_name);
                candidates.push(sibling.join("out").join(&slug));
                candidates.push(sibling.join("out").join("windows-x86_64"));
            }
        }
    }
    if windows {
        for msys in ["C:/msys64/ucrt64", "C:/msys64/mingw64", "C:/msys64/clang64"] {
            candidates.push(PathBuf::from(msys));
        }
    }

    let ffmpeg = candidates
        .iter()
        .find(|c| {
            c.join("include/libavcodec/avcodec.h").is_file()
                || c.join("libavcodec/avcodec.h").is_file()
                || (c.join("include").is_dir() && c.join("libavformat").is_dir())
        })
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "no ffmpeg headers (libavcodec/avcodec.h) at {} (check FFMPEG_BUILD_DIR, or install mingw-w64-ucrt-x86_64-ffmpeg in MSYS2 UCRT64)",
                ffmpeg_build.join("out").join(&slug).display()
            )
        });

    let include_dir = if ffmpeg.join("include/libavcodec/avcodec.h").is_file() {
        ffmpeg.join("include")
    } else {
        ffmpeg.clone()
    };

    let production = if std::env::var("PROFILE").as_deref() == Ok("release") { "1" } else { "0" };
    let mut c = cc::Build::new();
    c.include(&native)
        .include(v4.join("quickjs/native"))
        .include(&include_dir)
        .opt_level(2)
        .warnings(false)
        .flag_if_supported("-w")
        .define("PRODUCTION", production);
    let platform_c = match target_os.as_str() {
        "macos" => APPLE_C,
        "windows" => WINDOWS_C,
        _ => LINUX_C,
    };
    if windows {
        c.define("MSE_WIN_HW", "1");
    }
    for source in COMMON_C.iter().chain(platform_c) {
        c.file(native.join(source));
    }
    c.compile("msehost_c");
    for entry in std::fs::read_dir(&native).unwrap().flatten() {
        println!("cargo:rerun-if-changed={}", entry.path().display());
    }

    let lib = if ffmpeg.join("lib").is_dir() {
        ffmpeg.join("lib")
    } else if ffmpeg.join("pack").is_dir() {
        ffmpeg.join("pack")
    } else if ffmpeg.join("bin").is_dir() {
        ffmpeg.join("bin")
    } else {
        ffmpeg.clone()
    };
    println!("cargo:rustc-link-search=native={}", lib.display());
    for name in LIBAV {
        println!("cargo:rustc-link-lib=dylib={name}");
    }
    println!("cargo:ffmpeg_lib={}", lib.display());
    // Windows has no rpath: the executable's build copies these DLLs beside itself.
    let is_msys_sysroot = ffmpeg.starts_with("C:/msys64");
    if windows && !is_msys_sysroot {
        let pack = if ffmpeg.join("pack").is_dir() {
            ffmpeg.join("pack")
        } else if ffmpeg.join("bin").is_dir() {
            ffmpeg.join("bin")
        } else {
            lib.clone()
        };
        println!("cargo:ffmpeg_dlls={}", pack.display());
    }
    if apple {
        link_apple(&native, production);
    } else if windows {
        for name in WINDOWS_LIBS {
            println!("cargo:rustc-link-lib=dylib={name}");
        }
        // The MinGW runtime the C threads on; ffmpeg's DLLs import the same libwinpthread-1.dll.
        println!("cargo:rustc-link-lib=dylib=winpthread");
    } else {
        for name in ["dl", "m", "pthread"] {
            println!("cargo:rustc-link-lib=dylib={name}");
        }
    }
}

fn link_apple(native: &std::path::Path, production: &str) {
    let mut objc = cc::Build::new();
    objc.include(native)
        .opt_level(2)
        .warnings(false)
        .flag("-fobjc-arc")
        .flag_if_supported("-w")
        .define("PRODUCTION", production);
    for source in APPLE_OBJC {
        objc.file(native.join(source));
    }
    objc.compile("msehost_objc");
    // rustc links with -nodefaultlibs, dropping clang's runtime, which `@available` checks call into.
    let probe = std::process::Command::new(objc.get_compiler().path())
        .arg("-print-file-name=libclang_rt.osx.a")
        .output()
        .expect("run the C compiler for its runtime library");
    let runtime = PathBuf::from(String::from_utf8_lossy(&probe.stdout).trim());
    assert!(runtime.is_file(), "no clang runtime at {} (libclang_rt.osx.a)", runtime.display());
    println!("cargo:rustc-link-search=native={}", runtime.parent().unwrap().display());
    println!("cargo:rustc-link-lib=static:-bundle=clang_rt.osx");
    for framework in APPLE_FRAMEWORKS {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    for name in ["z", "bz2", "iconv"] {
        println!("cargo:rustc-link-lib=dylib={name}");
    }
}
