use std::{
    env,
    error::Error,
    ffi::OsString,
    path::{Path, PathBuf},
};

const BUNDLE_MARKER: &str = "neu-jw.bundle";

struct Layout {
    bin_dir: PathBuf,
    development: Option<PathBuf>,
}

impl Layout {
    fn at(exe: &Path, source: &Path) -> Result<Self, Box<dyn Error>> {
        let parent = exe.parent().ok_or("无法定位程序目录")?;
        // Windows' canonicalize may return a device-prefix path even when a
        // normal drive path is sufficient. Dunce keeps the prefix when needed.
        let bin_dir = dunce::canonicalize(parent)?;
        let shipped = [BUNDLE_MARKER, "runtime", "models"]
            .iter()
            .any(|entry| bin_dir.join(entry).symlink_metadata().is_ok());
        let development = if shipped {
            None
        } else {
            dunce::canonicalize(source).ok()
        };
        Ok(Self {
            bin_dir,
            development,
        })
    }

    fn current() -> Result<Self, Box<dyn Error>> {
        Self::at(&env::current_exe()?, Path::new(env!("CARGO_MANIFEST_DIR")))
    }

    fn login(&self) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
        let runtime = self.bin_dir.join("runtime");
        let script = runtime.join("login.js");
        let node = runtime.join(if cfg!(windows) { "node.exe" } else { "node" });
        if node.is_file() && script.is_file() {
            return Ok((node, script));
        }
        if let Some(path) = self
            .development
            .as_ref()
            .map(|p| p.join("login.ts"))
            .filter(|p| p.is_file())
        {
            return Ok((PathBuf::from("node"), path));
        }
        Err("未找到完整的登录组件。请重新解压发布包，并保留 runtime 目录".into())
    }

    fn models(&self) -> Result<PathBuf, Box<dyn Error>> {
        let models = self.bin_dir.join("models");
        [
            Some(models),
            self.development.as_ref().map(|p| p.join("models")),
        ]
        .into_iter()
        .flatten()
        .find(|root| {
            ["det.rten", "rec.rten", "dict.txt"]
                .iter()
                .all(|file| root.join(file).is_file())
        })
        .ok_or_else(|| "缺少中文 OCR 模型。请重新解压发布包，并保留 models 目录".into())
    }
}

pub(super) fn login() -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    Layout::current()?.login()
}
pub(super) fn models() -> Result<PathBuf, Box<dyn Error>> {
    Layout::current()?.models()
}

pub(super) fn reference_seed(file: &str) -> Result<Option<PathBuf>, Box<dyn Error>> {
    let layout = Layout::current()?;
    let bundled = layout.bin_dir.join("reference").join(file);
    if bundled.is_file() {
        return Ok(Some(bundled));
    }
    Ok(layout
        .development
        .map(|root| root.join("data/reference").join(file))
        .filter(|path| path.is_file()))
}

fn state_override(value: Option<OsString>) -> Result<Option<PathBuf>, Box<dyn Error>> {
    let path = value.filter(|v| !v.is_empty()).map(PathBuf::from);
    if path.as_ref().is_some_and(|p| !p.is_absolute()) {
        return Err("XDG_STATE_HOME 必须是绝对路径".into());
    }
    Ok(path)
}

pub(super) fn state_home() -> Result<PathBuf, Box<dyn Error>> {
    if let Some(explicit) = state_override(env::var_os("XDG_STATE_HOME"))? {
        return Ok(explicit);
    }
    let legacy = dirs::home_dir().map(|p| p.join(".local").join("state"));
    let root = if cfg!(target_os = "macos") {
        let native = dirs::data_local_dir();
        // Keep an already logged-in profile usable without moving its files.
        if native
            .as_ref()
            .is_some_and(|p| p.join("neu-jw").join("login.json").is_file())
        {
            native
        } else if legacy
            .as_ref()
            .is_some_and(|p| p.join("neu-jw").join("login.json").is_file())
        {
            legacy
        } else {
            native
        }
    } else if cfg!(windows) {
        dirs::data_local_dir()
    } else {
        dirs::state_dir().or(legacy)
    };
    root.filter(|p| p.is_absolute())
        .ok_or_else(|| "无法确定用户状态目录。请设置绝对路径 XDG_STATE_HOME".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn bundle_with_unicode_spaces_does_not_fall_back_when_missing_files() {
        let temp = tempfile::tempdir().unwrap();
        let shipped = temp.path().join("中文 路径");
        let source = temp.path().join("开发 源码");
        fs::create_dir(&shipped).unwrap();
        fs::create_dir_all(source.join("models")).unwrap();
        fs::write(source.join("login.ts"), "").unwrap();
        for name in ["det.rten", "rec.rten", "dict.txt"] {
            fs::write(source.join("models").join(name), "").unwrap();
        }
        let exe = shipped.join(if cfg!(windows) {
            "neu-jw.exe"
        } else {
            "neu-jw"
        });
        let source_layout = Layout::at(&exe, &source).unwrap();
        assert!(source_layout.models().unwrap().ends_with("models"));
        assert!(source_layout.login().unwrap().1.ends_with("login.ts"));

        fs::write(shipped.join(BUNDLE_MARKER), "").unwrap();
        let incomplete = Layout::at(&exe, &source).unwrap();
        assert!(incomplete.models().is_err());
        assert!(incomplete.login().is_err());

        fs::create_dir(shipped.join("runtime")).unwrap();
        fs::write(shipped.join("runtime").join("login.js"), "").unwrap();
        fs::write(
            shipped
                .join("runtime")
                .join(if cfg!(windows) { "node.exe" } else { "node" }),
            "",
        )
        .unwrap();
        assert!(
            Layout::at(&exe, &source)
                .unwrap()
                .login()
                .unwrap()
                .1
                .starts_with(dunce::canonicalize(&shipped).unwrap())
        );
    }

    #[test]
    fn state_override_supports_native_absolute_paths_only() {
        let temp = tempfile::tempdir().unwrap();
        let p = temp.path().join("中文 空格");
        assert_eq!(
            state_override(Some(p.clone().into_os_string())).unwrap(),
            Some(p)
        );
        assert!(state_override(Some("relative/path".into())).is_err());
        assert_eq!(state_override(Some(OsString::new())).unwrap(), None);
        #[cfg(windows)]
        {
            assert!(state_override(Some(r"C:drive-relative".into())).is_err());
            assert!(state_override(Some(r"\root-relative".into())).is_err());
        }
    }
}
