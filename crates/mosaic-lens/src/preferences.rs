//! Optional per-user settings. The application never stores a plaintext token.
use crate::ai::Config;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    address: String,
    model: String,
    exact: bool,
    protected: Vec<u8>,
}
#[derive(Default)]
pub struct Fields {
    pub address: String,
    pub model: String,
    pub exact: bool,
    pub key: String,
}

#[cfg(windows)]
fn crypt(bytes: &[u8], binding: &str, encrypt: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let blob = |data: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let input = blob(bytes);
    let entropy = blob(binding.as_bytes());
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI borrows the input and entropy during these calls. On success it
    // allocates a fresh LocalAlloc buffer, copied and freed exactly once.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 || output.pbData.is_null() {
        return Err("Windows 无法处理已保存的 Key，请重新填写".into());
    }
    let out = unsafe {
        let buf = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let out = buf.to_vec();
        buf.fill(0);
        LocalFree(output.pbData.cast());
        out
    };
    Ok(out)
}
#[cfg(not(windows))]
fn crypt(_: &[u8], _: &str, _: bool) -> Result<Vec<u8>, String> {
    Err("当前平台仅支持在本次会话使用 Key".into())
}

pub fn location(profile: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(dir) = profile {
        return Ok(dir.join("ai.json"));
    }
    std::env::var_os("LOCALAPPDATA")
        .map(|s| PathBuf::from(s).join("MosaicLens").join("ai.json"))
        .ok_or_else(|| "无法找到本机设置目录".into())
}

pub fn read(path: &Path) -> Result<Fields, String> {
    if !path.exists() {
        return Ok(Fields::default());
    }
    let bad = "暂时无法读取 AI 设置，请重新配置";
    if fs::metadata(path).map_err(|_| bad)?.len() > 96 * 1024 {
        return Err(bad.into());
    }
    let saved: Saved =
        serde_json::from_slice(&fs::read(path).map_err(|_| bad)?).map_err(|_| bad)?;
    let url = crate::ai::endpoint(&saved.address, saved.exact)?;
    let key = if saved.protected.is_empty() {
        String::new()
    } else {
        String::from_utf8(crypt(&saved.protected, url.as_str(), false)?).map_err(|_| bad)?
    };
    Ok(Fields {
        address: saved.address,
        model: saved.model,
        exact: saved.exact,
        key,
    })
}
pub fn save(
    path: &Path,
    address: &str,
    exact: bool,
    cfg: &Config,
    remember: bool,
) -> Result<(), String> {
    let protected = if remember && !cfg.key.is_empty() {
        crypt(cfg.key.as_bytes(), cfg.endpoint.as_str(), true)?
    } else {
        Vec::new()
    };
    let settings = Saved {
        address: address.trim().to_owned(),
        model: cfg.model.clone(),
        exact,
        protected,
    };
    let bad = "无法保存 AI 设置，请检查当前用户的本地目录权限";
    let parent = path.parent().ok_or(bad)?;
    fs::create_dir_all(parent).map_err(|_| bad)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let json = serde_json::to_vec_pretty(&settings).map_err(|_| bad)?;
    fs::write(&tmp, json).map_err(|_| bad)?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(tmp);
        return Err(bad.into());
    }
    Ok(())
}
pub fn clear(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("无法清除已保存设置，请检查文件权限".into()),
    }
}
