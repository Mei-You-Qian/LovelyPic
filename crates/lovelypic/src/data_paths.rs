//! Fresh profiles use LovelyPic. Reuse each existing data set in place so
//! upgrading never copies models, moves user files or resets calibration.
//! When `--data-dir` or `LOVELY_PIC_DATA_DIR` is configured, all data sets
//! stay isolated inside that directory (skipping legacy `LovelyPNG` fallback),
//! while `LOVELY_PIC_MODELS_DIR` optionally overrides only the ONNX models dir.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub(crate) const ENV_DATA_DIR: &str = "LOVELY_PIC_DATA_DIR";
pub(crate) const ENV_MODELS_DIR: &str = "LOVELY_PIC_MODELS_DIR";

static DATA_DIR_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

pub(crate) fn set_data_dir_override(dir: PathBuf) {
    let _ = DATA_DIR_OVERRIDE.set(dir);
}

pub(crate) fn active_data_dir_override() -> Option<&'static Path> {
    DATA_DIR_OVERRIDE.get().map(PathBuf::as_path)
}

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

    fn resolve_with(
        self,
        cli_data_dir: Option<&Path>,
        env_data_dir: Option<&Path>,
        env_models_dir: Option<&Path>,
        appdata: Option<&Path>,
        localappdata: Option<&Path>,
        home: Option<&Path>,
    ) -> PathBuf {
        if matches!(self, Self::Models) {
            if let Some(models_dir) = env_models_dir {
                return models_dir.to_path_buf();
            }
        }
        if let Some(override_dir) = cli_data_dir.or(env_data_dir) {
            return override_dir.join(self.leaf());
        }
        let root = match self {
            Self::Settings => appdata.or(localappdata),
            Self::Calibration => localappdata.or(appdata),
            Self::Models => appdata,
        };
        if let Some(parent) = root {
            self.under(parent, false)
        } else if let Some(home_dir) = home {
            self.under(home_dir, true)
        } else {
            self.under(&std::env::temp_dir(), false)
        }
    }

    pub(crate) fn path(self) -> PathBuf {
        let get = |key: &str| {
            std::env::var_os(key)
                .filter(|v| !v.to_string_lossy().trim().is_empty())
                .map(PathBuf::from)
        };
        let env_data_dir = get(ENV_DATA_DIR);
        let env_models_dir = get(ENV_MODELS_DIR);
        let appdata = get("APPDATA");
        let localappdata = get("LOCALAPPDATA");
        let home = get("USERPROFILE").or_else(|| get("HOME"));
        self.resolve_with(
            active_data_dir_override(),
            env_data_dir.as_deref(),
            env_models_dir.as_deref(),
            appdata.as_deref(),
            localappdata.as_deref(),
            home.as_deref(),
        )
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

    #[test]
    fn data_dir_and_models_dir_overrides_skip_legacy_fallback() {
        use std::fs;
        use DataSet::*;
        let temp = std::env::temp_dir().join(format!(
            "lovelypic-override-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let legacy_root = temp.join("roaming");
        let legacy_dir = legacy_root.join("LovelyPNG");
        fs::create_dir_all(legacy_dir.join("models")).unwrap();
        fs::write(legacy_dir.join("settings.json"), b"legacy").unwrap();
        fs::write(legacy_dir.join("calibration-v1.json"), b"legacy").unwrap();

        let case_data = temp.join("case-data");
        let cli_data = temp.join("cli-data");
        let shared_models = temp.join("shared-models");

        // ENV data dir isolates all datasets and never falls back to legacy LovelyPNG.
        assert_eq!(
            Settings.resolve_with(
                None,
                Some(&case_data),
                None,
                Some(&legacy_root),
                Some(&legacy_root),
                None
            ),
            case_data.join("settings.json")
        );
        assert_eq!(
            Calibration.resolve_with(
                None,
                Some(&case_data),
                None,
                Some(&legacy_root),
                Some(&legacy_root),
                None
            ),
            case_data.join("calibration-v1.json")
        );
        assert_eq!(
            Models.resolve_with(
                None,
                Some(&case_data),
                None,
                Some(&legacy_root),
                Some(&legacy_root),
                None
            ),
            case_data.join("models")
        );

        // CLI --data-dir takes precedence over LOVELY_PIC_DATA_DIR.
        assert_eq!(
            Settings.resolve_with(
                Some(&cli_data),
                Some(&case_data),
                None,
                Some(&legacy_root),
                Some(&legacy_root),
                None
            ),
            cli_data.join("settings.json")
        );

        // LOVELY_PIC_MODELS_DIR overrides only Models, keeping Settings/Calibration isolated.
        assert_eq!(
            Models.resolve_with(
                Some(&cli_data),
                Some(&case_data),
                Some(&shared_models),
                Some(&legacy_root),
                Some(&legacy_root),
                None
            ),
            shared_models
        );
        assert_eq!(
            Settings.resolve_with(
                Some(&cli_data),
                Some(&case_data),
                Some(&shared_models),
                Some(&legacy_root),
                Some(&legacy_root),
                None
            ),
            cli_data.join("settings.json")
        );

        fs::remove_dir_all(temp).unwrap();
    }
}
