#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

fn main() {
    #[cfg(not(all(target_os = "windows", not(debug_assertions))))]
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(target_os = "windows")]
    {
        // Compile HLSL shaders
        #[cfg(not(debug_assertions))]
        compile_shaders();
    }
}

#[cfg(all(target_os = "windows", not(debug_assertions)))]
mod shader_compilation {
    use std::{
        ffi::{CString, c_char, c_void},
        fmt::Write as _,
        fs,
        io::Write,
        path::{Path, PathBuf},
        process::{self, Command},
        ptr,
    };

    pub fn compile_shaders() {
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let shader_path = manifest_dir.join("src/shaders.hlsl");
        let include_path = manifest_dir.join("src/alpha_correction.hlsl");
        let out_dir = std::env::var("OUT_DIR").unwrap();

        println!("cargo:rerun-if-changed={}", shader_path.display());
        println!("cargo:rerun-if-changed={}", include_path.display());

        // Define all modules
        let modules = [
            "quad",
            "shadow",
            "path_rasterization",
            "path_sprite",
            "underline",
            "monochrome_sprite",
            "subpixel_sprite",
            "polychrome_sprite",
        ];

        let rust_binding_path = format!("{}/shaders_bytes.rs", out_dir);
        if Path::new(&rust_binding_path).exists() {
            fs::remove_file(&rust_binding_path)
                .expect("Failed to remove existing Rust binding file");
        }

        if let Some(fxc_path) = find_fxc_compiler() {
            for module in modules {
                compile_shader_for_module(
                    module,
                    &out_dir,
                    &fxc_path,
                    shader_path.to_str().unwrap(),
                    &rust_binding_path,
                );
            }
        } else {
            compile_shaders_with_d3dcompiler(&modules, &shader_path, &rust_binding_path);
        }
    }

    /// Locate `binary` in the newest installed Windows SDK.
    pub fn find_latest_windows_sdk_binary(
        binary: &str,
    ) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
        let key = windows_registry::LOCAL_MACHINE
            .open("SOFTWARE\\WOW6432Node\\Microsoft\\Microsoft SDKs\\Windows\\v10.0")?;

        let install_folder: String = key.get_string("InstallationFolder")?; // "C:\Program Files (x86)\Windows Kits\10\"
        let install_folder_bin = Path::new(&install_folder).join("bin");

        let mut versions: Vec<_> = std::fs::read_dir(&install_folder_bin)?
            .flatten()
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();

        versions.sort_by_key(|s| {
            s.split('.')
                .filter_map(|p| p.parse().ok())
                .collect::<Vec<u32>>()
        });

        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            _ => Err(format!(
                "Unsupported architecture: {}",
                std::env::consts::ARCH
            ))?,
        };

        if let Some(highest_version) = versions.last() {
            return Ok(Some(
                install_folder_bin
                    .join(highest_version)
                    .join(arch)
                    .join(binary),
            ));
        }

        Ok(None)
    }

    /// You can set the `GPUI_FXC_PATH` environment variable to specify the path to the fxc.exe compiler.
    fn find_fxc_compiler() -> Option<String> {
        // Check environment variable
        if let Ok(path) = std::env::var("GPUI_FXC_PATH")
            && Path::new(&path).exists()
        {
            return Some(path);
        }

        // Try to find in PATH
        // NOTE: This has to be `where.exe` on Windows, not `where`, it must be ended with `.exe`
        if let Ok(output) = std::process::Command::new("where.exe")
            .arg("fxc.exe")
            .output()
            && output.status.success()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(first_line) = stdout
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && Path::new(line).exists())
            {
                return Some(first_line.to_string());
            }
        }

        if let Ok(Some(path)) = find_latest_windows_sdk_binary("fxc.exe")
            && path.exists()
        {
            return Some(path.to_string_lossy().into_owned());
        }

        None
    }

    #[repr(C)]
    struct D3DBlobVtbl {
        query_interface:
            unsafe extern "system" fn(*mut D3DBlob, *const u8, *mut *mut c_void) -> i32,
        add_ref: unsafe extern "system" fn(*mut D3DBlob) -> u32,
        release: unsafe extern "system" fn(*mut D3DBlob) -> u32,
        get_buffer_pointer: unsafe extern "system" fn(*mut D3DBlob) -> *const u8,
        get_buffer_size: unsafe extern "system" fn(*mut D3DBlob) -> usize,
    }

    #[repr(C)]
    struct D3DBlob {
        vtbl: *const D3DBlobVtbl,
    }

    type D3DCompileFromFileFn = unsafe extern "system" fn(
        p_file_name: *const u16,
        p_defines: *const c_void,
        p_include: *const c_void,
        p_entrypoint: *const c_char,
        p_target: *const c_char,
        flags1: u32,
        flags2: u32,
        pp_code: *mut *mut D3DBlob,
        pp_error_msgs: *mut *mut D3DBlob,
    ) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
        fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
        fn FreeLibrary(h_lib_module: *mut c_void) -> i32;
    }

    fn compile_shaders_with_d3dcompiler(
        modules: &[&str],
        shader_path: &Path,
        rust_binding_path: &str,
    ) {
        let module = unsafe { LoadLibraryA(b"d3dcompiler_47.dll\0".as_ptr()) };
        if module.is_null() {
            panic!("Failed to find fxc.exe and failed to load d3dcompiler_47.dll");
        }

        let proc = unsafe { GetProcAddress(module, b"D3DCompileFromFile\0".as_ptr()) };
        if proc.is_null() {
            unsafe { FreeLibrary(module) };
            panic!("Failed to locate D3DCompileFromFile in d3dcompiler_47.dll");
        }

        let d3d_compile_from_file =
            unsafe { std::mem::transmute::<*mut c_void, D3DCompileFromFileFn>(proc) };
        let wide_path: Vec<u16> = shader_path
            .to_str()
            .expect("Shader path is not valid UTF-8")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        // D3DCOMPILE_OPTIMIZATION_LEVEL3 = (1 << 15) — matches fxc /O3
        const D3DCOMPILE_OPTIMIZATION_LEVEL3: u32 = 1 << 15;
        // D3D_COMPILE_STANDARD_FILE_INCLUDE = (ID3DInclude*)(UINT_PTR)1
        let standard_include = 1usize as *const c_void;

        let mut bindings = String::new();
        for &shader_module in modules {
            let stages = [
                ("vertex", "vs_4_1", "VERTEX_BYTES"),
                ("fragment", "ps_4_1", "FRAGMENT_BYTES"),
            ];
            for (stage, target, suffix) in stages {
                let entry_name = format!("{shader_module}_{stage}");
                let entry_cstr = CString::new(entry_name.as_str()).unwrap();
                let target_cstr = CString::new(target).unwrap();

                let mut code_blob: *mut D3DBlob = ptr::null_mut();
                let mut error_blob: *mut D3DBlob = ptr::null_mut();

                let hr = unsafe {
                    d3d_compile_from_file(
                        wide_path.as_ptr(),
                        ptr::null(),
                        standard_include,
                        entry_cstr.as_ptr(),
                        target_cstr.as_ptr(),
                        D3DCOMPILE_OPTIMIZATION_LEVEL3,
                        0,
                        &mut code_blob,
                        &mut error_blob,
                    )
                };

                if hr < 0 || code_blob.is_null() {
                    let error_msg = if !error_blob.is_null() {
                        unsafe {
                            let ptr = ((*(*error_blob).vtbl).get_buffer_pointer)(error_blob);
                            let len = ((*(*error_blob).vtbl).get_buffer_size)(error_blob);
                            let raw = std::slice::from_raw_parts(ptr, len);
                            let msg = String::from_utf8_lossy(raw).trim_end_matches('\0').to_owned();
                            ((*(*error_blob).vtbl).release)(error_blob);
                            msg
                        }
                    } else {
                        format!("HRESULT 0x{hr:08x}")
                    };
                    if !code_blob.is_null() {
                        unsafe { ((*(*code_blob).vtbl).release)(code_blob) };
                    }
                    unsafe { FreeLibrary(module) };
                    panic!("d3dcompiler_47 failed for {entry_name}: {error_msg}");
                }

                if !error_blob.is_null() {
                    unsafe { ((*(*error_blob).vtbl).release)(error_blob) };
                }

                let bytes = unsafe {
                    let ptr = ((*(*code_blob).vtbl).get_buffer_pointer)(code_blob);
                    let len = ((*(*code_blob).vtbl).get_buffer_size)(code_blob);
                    let slice = std::slice::from_raw_parts(ptr, len).to_vec();
                    ((*(*code_blob).vtbl).release)(code_blob);
                    slice
                };

                let const_name = format!("{}_{}", shader_module.to_uppercase(), suffix);
                let _ = write!(bindings, "const {const_name}: &[u8] = &[");
                for (i, byte) in bytes.iter().enumerate() {
                    if i > 0 {
                        bindings.push_str(", ");
                    }
                    let _ = write!(bindings, "{byte}");
                }
                bindings.push_str("];\n");
            }
        }

        unsafe { FreeLibrary(module) };

        fs::write(rust_binding_path, bindings.as_bytes())
            .expect("Failed to write Rust shader binding file");
    }

    fn compile_shader_for_module(
        module: &str,
        out_dir: &str,
        fxc_path: &str,
        shader_path: &str,
        rust_binding_path: &str,
    ) {
        // Compile vertex shader
        let output_file = format!("{}/{}_vs.h", out_dir, module);
        let const_name = format!("{}_VERTEX_BYTES", module.to_uppercase());
        compile_shader_impl(
            fxc_path,
            &format!("{module}_vertex"),
            &output_file,
            &const_name,
            shader_path,
            "vs_4_1",
        );
        generate_rust_binding(&const_name, &output_file, rust_binding_path);

        // Compile fragment shader
        let output_file = format!("{}/{}_ps.h", out_dir, module);
        let const_name = format!("{}_FRAGMENT_BYTES", module.to_uppercase());
        compile_shader_impl(
            fxc_path,
            &format!("{module}_fragment"),
            &output_file,
            &const_name,
            shader_path,
            "ps_4_1",
        );
        generate_rust_binding(&const_name, &output_file, rust_binding_path);
    }

    fn compile_shader_impl(
        fxc_path: &str,
        entry_point: &str,
        output_path: &str,
        var_name: &str,
        shader_path: &str,
        target: &str,
    ) {
        let output = Command::new(fxc_path)
            .args([
                "/T",
                target,
                "/E",
                entry_point,
                "/Fh",
                output_path,
                "/Vn",
                var_name,
                "/O3",
                shader_path,
            ])
            .output();

        match output {
            Ok(result) => {
                if result.status.success() {
                    return;
                }
                println!(
                    "cargo::error=Shader compilation failed for {}:\n{}",
                    entry_point,
                    String::from_utf8_lossy(&result.stderr)
                );
                process::exit(1);
            }
            Err(e) => {
                println!("cargo::error=Failed to run fxc for {}: {}", entry_point, e);
                process::exit(1);
            }
        }
    }

    fn generate_rust_binding(const_name: &str, head_file: &str, output_path: &str) {
        let header_content = fs::read_to_string(head_file).expect("Failed to read header file");
        let const_definition = {
            let global_var_start = header_content.find("const BYTE").unwrap();
            let global_var = &header_content[global_var_start..];
            let equal = global_var.find('=').unwrap();
            global_var[equal + 1..].trim()
        };
        let rust_binding = format!(
            "const {}: &[u8] = &{}\n",
            const_name,
            const_definition.replace('{', "[").replace('}', "]")
        );
        let mut options = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(output_path)
            .expect("Failed to open Rust binding file");
        options
            .write_all(rust_binding.as_bytes())
            .expect("Failed to write Rust binding file");
    }
}

#[cfg(all(target_os = "windows", not(debug_assertions)))]
use shader_compilation::compile_shaders;
