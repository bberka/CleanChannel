use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf, sync::Arc};
use thiserror::Error;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub output: Option<String>,
    pub volume: f32,
    pub muted: bool,
    pub eq: EqSettings,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct EqSettings {
    pub enabled: bool,
    pub low_gain_db: f32,
    pub mid_gain_db: f32,
    pub high_gain_db: f32,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            low_gain_db: 0.0,
            mid_gain_db: 0.0,
            high_gain_db: 0.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub executable: Option<String>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    pub channels: BTreeMap<String, ChannelSettings>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChannelSettings {
    pub volume: f32,
    pub muted: bool,
    pub eq: EqSettings,
    pub output: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default = "default_channels")]
    pub channels: BTreeMap<String, Channel>,
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
    #[serde(default)]
    pub active_profile: Option<String>,
    #[serde(default = "default_shortcuts")]
    pub shortcuts: BTreeMap<String, String>,
    #[serde(default = "default_automation")]
    pub automation: bool,
    #[serde(default = "default_port")]
    pub api_port: u16,
}

fn default_channels() -> BTreeMap<String, Channel> {
    ["sound", "chat", "game", "mic"]
        .into_iter()
        .map(|id| {
            let channel = Channel {
                id: id.into(),
                name: capitalize(id),
                output: None,
                volume: 0.8,
                muted: false,
                eq: EqSettings::default(),
            };
            (id.into(), channel)
        })
        .collect()
}
fn capitalize(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}
fn default_shortcuts() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("full_mute".into(), "CTRL+SHIFT+M".into()),
        ("full_off".into(), "CTRL+SHIFT+O".into()),
    ])
}
fn normalize_executable(value: &str) -> String {
    std::path::Path::new(value.trim())
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .strip_suffix(".exe")
        .unwrap_or_else(|| {
            std::path::Path::new(value.trim())
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
        })
        .to_ascii_lowercase()
}
fn default_enabled() -> bool {
    true
}
fn default_automation() -> bool {
    true
}
fn default_port() -> u16 {
    47831
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            channels: default_channels(),
            profiles: BTreeMap::new(),
            active_profile: None,
            shortcuts: default_shortcuts(),
            automation: true,
            api_port: default_port(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct RuntimeState {
    pub running: bool,
    pub full_mute: bool,
    pub full_off: bool,
    pub audio_available: bool,
    pub status: String,
    pub focused_process: Option<String>,
    pub active_profile: Option<String>,
    pub channels: BTreeMap<String, ChannelRuntime>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct ChannelRuntime {
    pub peak: f32,
    pub active: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub settings: Settings,
    pub runtime: RuntimeState,
}

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("unknown channel: {0}")]
    UnknownChannel(String),
    #[error("unknown profile: {0}")]
    UnknownProfile(String),
    #[error("invalid {field}: {message}")]
    Invalid { field: String, message: String },
    #[error("configuration I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("configuration format: {0}")]
    Format(#[from] toml::de::Error),
}

#[derive(Clone)]
pub struct Core {
    settings: Arc<RwLock<Settings>>,
    runtime: Arc<RwLock<RuntimeState>>,
    path: Option<PathBuf>,
}

impl Core {
    pub fn new(settings: Settings, path: Option<PathBuf>) -> Self {
        let runtime = RuntimeState {
            channels: settings
                .channels
                .keys()
                .map(|id| (id.clone(), ChannelRuntime::default()))
                .collect(),
            ..Default::default()
        };
        Self {
            settings: Arc::new(RwLock::new(settings)),
            runtime: Arc::new(RwLock::new(runtime)),
            path,
        }
    }
    pub fn load() -> Result<Self, CoreError> {
        let path = directories::ProjectDirs::from("com", "CleanChannel", "CleanChannel")
            .map(|dirs| dirs.config_dir().join("settings.toml"));
        let settings = match &path {
            Some(path) if path.exists() => toml::from_str(&fs::read_to_string(path)?)?,
            _ => Settings::default(),
        };
        Ok(Self::new(settings, path))
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut runtime = self.runtime.read().clone();
        runtime.active_profile = self.settings.read().active_profile.clone();
        Snapshot {
            settings: self.settings.read().clone(),
            runtime,
        }
    }
    pub fn save(&self) -> Result<(), CoreError> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let encoded =
            toml::to_string_pretty(&*self.settings.read()).expect("settings are serializable");
        let temporary = path.with_extension("toml.tmp");
        fs::write(&temporary, encoded)?;
        fs::rename(temporary, path)?;
        Ok(())
    }
    fn channel_mut(
        &self,
        id: &str,
    ) -> Result<parking_lot::RwLockWriteGuard<'_, Settings>, CoreError> {
        if !self.settings.read().channels.contains_key(id) {
            return Err(CoreError::UnknownChannel(id.into()));
        }
        Ok(self.settings.write())
    }
    pub fn set_volume(&self, id: &str, volume: f32) -> Result<(), CoreError> {
        if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
            return Err(CoreError::Invalid {
                field: "volume".into(),
                message: "expected 0..=1".into(),
            });
        }
        self.channel_mut(id)?
            .channels
            .get_mut(id)
            .expect("checked")
            .volume = volume;
        self.save()
    }
    pub fn set_mute(&self, id: &str, muted: bool) -> Result<(), CoreError> {
        self.channel_mut(id)?
            .channels
            .get_mut(id)
            .expect("checked")
            .muted = muted;
        self.save()
    }
    pub fn set_output(&self, id: &str, output: Option<String>) -> Result<(), CoreError> {
        self.channel_mut(id)?
            .channels
            .get_mut(id)
            .expect("checked")
            .output = output;
        self.save()
    }
    pub fn set_eq(&self, id: &str, eq: EqSettings) -> Result<(), CoreError> {
        for (name, gain) in [
            ("low_gain_db", eq.low_gain_db),
            ("mid_gain_db", eq.mid_gain_db),
            ("high_gain_db", eq.high_gain_db),
        ] {
            if !gain.is_finite() || !(-24.0..=24.0).contains(&gain) {
                return Err(CoreError::Invalid {
                    field: name.into(),
                    message: "expected -24..=24 dB".into(),
                });
            }
        }
        self.channel_mut(id)?
            .channels
            .get_mut(id)
            .expect("checked")
            .eq = eq;
        self.save()
    }
    pub fn set_full_mute(&self, muted: bool) -> Result<(), CoreError> {
        self.runtime.write().full_mute = muted;
        Ok(())
    }
    pub fn set_full_off(&self, off: bool) -> Result<(), CoreError> {
        self.runtime.write().full_off = off;
        Ok(())
    }
    pub fn set_audio_state(&self, available: bool, status: String) {
        let mut state = self.runtime.write();
        state.audio_available = available;
        state.status = status;
        state.running = available;
    }
    pub fn set_meter(&self, id: &str, peak: f32, active: bool) {
        if let Some(channel) = self.runtime.write().channels.get_mut(id) {
            channel.peak = peak;
            channel.active = active;
        }
    }
    pub fn activate_profile(&self, id: &str) -> Result<(), CoreError> {
        let profile = self
            .settings
            .read()
            .profiles
            .get(id)
            .cloned()
            .ok_or_else(|| CoreError::UnknownProfile(id.into()))?;
        {
            let mut settings = self.settings.write();
            for (channel_id, desired) in profile.channels {
                if let Some(channel) = settings.channels.get_mut(&channel_id) {
                    channel.volume = desired.volume;
                    channel.muted = desired.muted;
                    channel.eq = desired.eq;
                    channel.output = desired.output;
                }
            }
            settings.active_profile = Some(id.into());
        }
        self.save()
    }
    pub fn set_focus(&self, executable: Option<String>) -> Result<bool, CoreError> {
        let changed = self.runtime.read().focused_process != executable;
        self.runtime.write().focused_process = executable.clone();
        if !changed || !self.settings.read().automation {
            return Ok(false);
        }
        let name = executable
            .as_deref()
            .map(normalize_executable)
            .unwrap_or_default();
        let next =
            self.settings
                .read()
                .profiles
                .iter()
                .filter(|(_, profile)| {
                    profile.enabled
                        && profile.executable.as_deref().is_some_and(|exe| {
                            !name.is_empty() && normalize_executable(exe) == name
                        })
                })
                .max_by_key(|(_, profile)| profile.priority)
                .map(|(id, _)| id.clone());
        match next {
            Some(id) if self.settings.read().active_profile.as_deref() != Some(&id) => {
                self.activate_profile(&id)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_have_stable_channels() {
        assert_eq!(
            Core::new(Settings::default(), None)
                .snapshot()
                .settings
                .channels
                .len(),
            4
        );
    }
    #[test]
    fn volume_is_validated() {
        let core = Core::new(Settings::default(), None);
        assert!(core.set_volume("sound", 2.0).is_err());
        assert_eq!(core.snapshot().settings.channels["sound"].volume, 0.8);
    }
    #[test]
    fn focused_profile_applies_atomically() {
        let mut settings = Settings::default();
        let mut sound = ChannelSettings {
            volume: 0.25,
            muted: true,
            eq: EqSettings::default(),
            output: None,
        };
        sound.eq.low_gain_db = 4.0;
        settings.profiles.insert(
            "game".into(),
            Profile {
                id: "game".into(),
                name: "Game".into(),
                executable: Some("game.exe".into()),
                priority: 0,
                enabled: true,
                channels: BTreeMap::from([("sound".into(), sound)]),
            },
        );
        let core = Core::new(settings, None);
        assert!(core.set_focus(Some("GAME.EXE".into())).unwrap());
        assert_eq!(core.snapshot().settings.channels["sound"].volume, 0.25);
        assert_eq!(
            core.snapshot().runtime.active_profile.as_deref(),
            Some("game")
        );
    }
}
