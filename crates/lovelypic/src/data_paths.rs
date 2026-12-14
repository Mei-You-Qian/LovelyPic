//! Fresh profiles use LovelyPic. Reuse each existing data set in place so
//! upgrading never copies models, moves user files or resets calibration.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub(crate) enum DataSet {
    Settings,
    Models,
    Calibration,
}

impl DataSet {
    fn leaf(self) -> &'static str {
        match self {
            Self::Settings => "settings.json",
            Self::Models => "models",
            Self::Calibration => "calibration-v1.json",
        }
    }

    fn under(self, parent: &Path, home: bool) -> PathBuf {
        let (current, old) = if home {
            let previous = if matches!(self, Self::Models) {
                ".lovely-png"
            } else {
                ".lovelypng"
            };
            (".lovelypic", previous)
        } else {
            ("LovelyPic", "LovelyPNG")
        };
        let new = parent.join(current).join(self.leaf());
        let legacy = parent.join(old).join(self.leaf());
        if !new.exists() && legacy.exists() {
            legacy
        } else {
            new
        }
    }

    pub(crate) fn path(self) -> PathBuf {
        let get = |key: &str| {
            std::env::var_os(key)
                .filter(|v| !v.to_string_lossy().trim().is_empty())
                .map(PathBuf::from)
        };
        let root = match self {
            Self::Settings => get("APPDATA").or_else(|| get("LOCALAPPDATA")),
            Self::Calibration => get("LOCALAPPDATA").or_else(|| get("APPDATA")),
            Self::Models => get("APPDATA"),
        };
        if let Some(parent) = root {
            self.under(&parent, false)
        } else if let Some(home) = get("USERPROFILE").or_else(|| get("HOME")) {
            self.under(&home, true)
        } else {
            self.under(&std::env::temp_dir(), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_new_data_and_reuses_legacy_files_independently() {
        use std::fs;
        use DataSet::*;
        let temp = std::env::temp_dir().join(format!(
            "lovelypic-profiles-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old = temp.join("LovelyPNG");
        let new = temp.join("LovelyPic");
        fs::create_dir_all(old.join("models")).unwrap();
        fs::write(old.join("settings.json"), b"original").unwrap();
        assert_eq!(Models.under(&temp, false), old.join("models"));
        assert_eq!(Settings.under(&temp, false), old.join("settings.json"));
        assert_eq!(
            Calibration.under(&temp, false),
            new.join("calibration-v1.json")
        );
        fs::write(old.join("calibration-v1.json"), b"example").unwrap();
        fs::create_dir(&new).unwrap();
        fs::write(new.join("settings.json"), b"new").unwrap();
        assert_eq!(Settings.under(&temp, false), new.join("settings.json"));
        assert_eq!(
            Calibration.under(&temp, false),
            old.join("calibration-v1.json")
        );
        assert_eq!(Models.under(&temp, false), old.join("models"));
        assert_eq!(fs::read(old.join("settings.json")).unwrap(), b"original");
        assert_eq!(Models.under(&temp, true), temp.join(".lovelypic/models"));
        fs::remove_dir_all(temp).unwrap();
    }
}
