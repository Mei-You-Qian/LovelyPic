fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rustc-check-cfg=cfg(wechat_qr)");

    #[cfg(target_os = "windows")]
    embed_windows_icon();

    #[cfg(all(windows, feature = "wechat-qr"))]
    if std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-msvc") {
        build_wechat_qr();
    }
}

#[cfg(all(windows, feature = "wechat-qr"))]
fn build_wechat_qr() {
    use std::{env, path::PathBuf, process::Command};

    println!("cargo:rerun-if-changed=native/wechat");
    // Cargo can put the package and its hash in one or two directories.
    // Anchor at <target>/<profile>/build so both profiles share target/wechat.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let cache = out
        .ancestors()
        .find(|dir| dir.ends_with("build"))
        .and_then(|dir| dir.parent()?.parent())
        .expect("Cannot locate Cargo target directory for the WeChat QR runtime")
        .join("wechat");
    let tool = cc::windows_registry::find_tool("x86_64-pc-windows-msvc", "cl.exe")
        .expect("The WeChat QR build requires Visual Studio C++ tools");
    let jobs = env::var("NUM_JOBS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(2)
        .clamp(1, 10);
    let status = Command::new("cmake")
        .envs(tool.get_envs())
        .env("VSLANG", "1033")
        .arg(format!(
            "-DCACHE_DIR={}",
            cache.display().to_string().replace('\\', "/")
        ))
        .arg(format!("-DJOBS={jobs}"))
        .args(["-P", "native/wechat/build.cmake"])
        .status()
        .expect("Install CMake and Ninja or build with --no-default-features");
    assert!(
        status.success(),
        "WeChat QR build failed. See CMake output above."
    );
    println!(
        "cargo:rustc-env=WECHAT_QR_DIR={}",
        cache.join("runtime").display()
    );
    println!("cargo:rustc-cfg=wechat_qr");
}

#[cfg(target_os = "windows")]
fn embed_windows_icon() {
    use std::env;
    use std::fs;
    use std::path::PathBuf;

    // Only embed resources when actually targeting Windows (supports cross-check hygiene).
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be set"));
    let ico_path = manifest_dir.join("assets").join("app.ico");
    assert!(
        ico_path.exists(),
        "Missing Windows application icon at {}",
        ico_path.display()
    );

    // Use forward slashes in the RC string literal so rc.exe / windres never interpret backslashes as escapes.
    let ico_rc_path = ico_path.to_string_lossy().replace('\\', "/");

    let major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".to_string());
    let minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "1".to_string());
    let patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".to_string());
    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());

    // IMPORTANT:
    // 1. Resource ID `1` is used both by Windows Explorer (lowest numeric icon ID) AND by
    //    `gpui 0.2.2`'s `load_icon()` (`LoadImageW(module, PCWSTR(1 as _), IMAGE_ICON, ...)`).
    // 2. Intentionally do NOT embed `RT_MANIFEST` here because `gpui 0.2.2` already embeds
    //    `1 RT_MANIFEST` via its `windows-manifest` feature; adding another would cause CVT1100.
    let rc_content = format!(
        r#"1 ICON "{ico_rc_path}"

1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "FileDescription", "LovelyPic - Image Forensics and PNG Studio"
            VALUE "FileVersion", "{pkg_version}"
            VALUE "InternalName", "lovelypic"
            VALUE "OriginalFilename", "lovelypic.exe"
            VALUE "ProductName", "LovelyPic"
            VALUE "ProductVersion", "{pkg_version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR must be set"));
    let rc_path = out_dir.join("lovelypic_icon.rc");
    fs::write(&rc_path, rc_content).expect("Failed to write generated Windows .rc file");

    embed_resource::compile(&rc_path, embed_resource::NONE)
        .manifest_required()
        .expect("Failed to compile Windows icon resource");
}
