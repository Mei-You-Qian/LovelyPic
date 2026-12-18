use std::{env, fs, path::PathBuf};
fn main() {
    // The Windows GDI fixtures compare actual YaHei glyph metrics. A fallback
    // font installed on a headless build server has different advances.
    println!("cargo:rustc-check-cfg=cfg(has_yahei)");
    if let Some(dir) = env::var_os("WINDIR") {
        let yahei = PathBuf::from(dir).join("Fonts/msyh.ttc");
        if yahei.is_file() {
            println!("cargo:rerun-if-changed={}", yahei.display());
            println!("cargo:rustc-cfg=has_yahei");
        }
    }
    println!("cargo:rerun-if-env-changed=MISANS_TTF");
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("builtin.ttf");
    if let Some(font) = env::var_os("MISANS_TTF") {
        println!("cargo:rerun-if-changed={}", PathBuf::from(&font).display());
        fs::copy(font, path).expect("Set MISANS_TTF to the original MiSans-Medium.ttf file");
    } else {
        fs::write(path, []).unwrap();
    }
}
