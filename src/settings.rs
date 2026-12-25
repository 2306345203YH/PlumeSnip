use crate::{capture::Mode, hotkey::Shortcut};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Brush {
    pub rgb: [u8; 3],
    pub width: f32,
    pub square: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub hotkey: String,
    #[serde(default)] // 1.0 stored the selected shortcut directly in hotkey.
    pub use_win_shift_s: bool,
    pub tray: bool,
    pub auto_copy: bool,
    pub copy_edits: bool,
    pub prompt: bool,
    pub dim: bool,
    pub border: bool,
    pub border_width: u8,
    pub ink: [u8; 3],
    pub show_hints: bool,
    pub url: bool,
    pub touch: bool,
    pub multi: bool,
    pub mode: Mode,
    pub delay: u8,
    pub brushes: [Brush; 3],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "Ctrl+Alt+X".into(),
            use_win_shift_s: false,
            tray: true,
            auto_copy: true,
            copy_edits: false,
            prompt: true,
            dim: true,
            border: false,
            border_width: 1,
            ink: [237, 50, 42],
            show_hints: true,
            url: false,
            touch: false,
            multi: false,
            mode: Mode::Rect,
            delay: 0,
            brushes: [
                Brush {
                    rgb: [229, 44, 58],
                    width: 4.,
                    square: false,
                },
                Brush {
                    rgb: [31, 44, 60],
                    width: 3.,
                    square: false,
                },
                Brush {
                    rgb: [255, 225, 0],
                    width: 20.,
                    square: true,
                },
            ],
        }
    }
}

impl Settings {
    pub fn active_hotkey(&self) -> &str {
        if self.use_win_shift_s {
            "Win+Shift+S"
        } else {
            &self.hotkey
        }
    }

    fn decode(data: &[u8]) -> io::Result<Self> {
        let mut prefs: Self = serde_json::from_slice(data)?;
        if Shortcut::is_shell_snip(&prefs.hotkey) {
            prefs.use_win_shift_s = true;
            prefs.hotkey = Self::default().hotkey;
        }
        Ok(prefs)
    }

    fn path(app: &str) -> io::Result<PathBuf> {
        let dir = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| io::Error::other("找不到本地应用数据目录"))?;
        Ok(PathBuf::from(dir).join(app).join("settings.json"))
    }

    pub fn read() -> io::Result<Self> {
        Self::read_from(Self::path("PlumeSnip")?, Self::path("SnipDesk")?)
    }

    fn read_from(current: PathBuf, legacy: PathBuf) -> io::Result<Self> {
        let data = match fs::read(current) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::read(legacy),
            result => result,
        };
        match data {
            Ok(data) => Self::decode(&data),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn write(&self) -> io::Result<()> {
        let path = Self::path("PlumeSnip")?;
        let dir = path.parent().expect("settings directory");
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.persist(path)?;
        Ok(())
    }
}

#[test]
fn upgrade_preserves_hotkey_and_respects_new_settings() {
    let root = tempfile::tempdir().unwrap();
    let (new, old) = (root.path().join("new"), root.path().join("old"));
    let read = || Settings::read_from(new.clone(), old.clone());
    let prefs = Settings {
        use_win_shift_s: true,
        ..Settings::default()
    };
    fs::write(&old, serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert_eq!(read().unwrap(), prefs);
    fs::write(&new, serde_json::to_vec(&Settings::default()).unwrap()).unwrap();
    assert_eq!(read().unwrap(), Settings::default());
    fs::write(&new, b"{}").unwrap();
    assert!(read().is_err());
}

#[test]
fn background_default_and_shortcut_toggle_survive_restart() {
    let mut s = Settings::default();
    assert!(s.tray);
    assert!(!s.use_win_shift_s);
    s.hotkey = "Ctrl+Shift+F5".into();
    s.use_win_shift_s = true;
    let mut loaded = Settings::decode(&serde_json::to_vec(&s).unwrap()).unwrap();
    assert_eq!(loaded.active_hotkey(), "Win+Shift+S");
    loaded.use_win_shift_s = false;
    assert_eq!(loaded.active_hotkey(), "Ctrl+Shift+F5");
}

#[test]
fn previous_shortcuts_are_migrated_without_changing_tray_preference() {
    let mut old = serde_json::to_value(Settings::default()).unwrap();
    old.as_object_mut().unwrap().remove("use_win_shift_s");
    old["tray"] = false.into();
    old["hotkey"] = "PrtSc".into();
    let custom = Settings::decode(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert_eq!(custom.active_hotkey(), "PrtSc");
    assert!(!custom.tray);
    old["hotkey"] = "shift + WIN + s".into();
    let mut migrated = Settings::decode(&serde_json::to_vec(&old).unwrap()).unwrap();
    assert!(migrated.use_win_shift_s);
    migrated.use_win_shift_s = false;
    assert_eq!(migrated.active_hotkey(), "Ctrl+Alt+X");
}

#[test]
fn preferences_round_trip() {
    let mut settings = Settings {
        mode: Mode::Free,
        delay: 10,
        border: true,
        ..Default::default()
    };
    settings.brushes[1].width = 7.;
    let data = serde_json::to_vec(&settings).unwrap();
    assert_eq!(serde_json::from_slice::<Settings>(&data).unwrap(), settings);
    assert!(serde_json::from_str::<Settings>("{}").is_err());
}
