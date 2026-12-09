use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct WindowState {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub has_position: bool,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: 1000.0,
            height: 700.0,
            x: 100.0,
            y: 100.0,
            has_position: false,
            maximized: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeMode,
    pub wrap: bool,
    pub zoom: f32,
    pub window: WindowState,
    pub last_dir: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            wrap: true,
            zoom: 1.0,
            window: WindowState::default(),
            last_dir: None,
            recent: Vec::new(),
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        let dir = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        dir.join("Notepad").join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        let Ok(json) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut settings: Self = serde_json::from_str(&json).unwrap_or_default();
        settings.zoom = settings.zoom.clamp(0.5, 3.0);
        settings.window.width = settings.window.width.clamp(480.0, 10000.0);
        settings.window.height = settings.window.height.clamp(320.0, 10000.0);
        settings.recent.truncate(10);
        settings
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        // Write next to the real file and rename, so a crash mid-write cannot
        // leave a truncated settings file behind.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        if let Err(error) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(error);
        }
        Ok(())
    }

    pub fn add_recent(&mut self, path: PathBuf) {
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(10);
    }
}
