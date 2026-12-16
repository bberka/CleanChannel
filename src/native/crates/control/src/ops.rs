//! Small shared operations used by more than one control surface.

use cleanchannel_core::{ChannelSettings, Core, CoreError, EqSettings, Profile};
use serde::Deserialize;

/// A partial EQ update merged onto a channel's current EQ settings.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EqPatch {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default, alias = "low")]
    pub low_gain_db: Option<f32>,
    #[serde(default, alias = "mid")]
    pub mid_gain_db: Option<f32>,
    #[serde(default, alias = "high")]
    pub high_gain_db: Option<f32>,
}

impl EqPatch {
    /// Apply the non-`None` fields to an existing EQ configuration.
    pub fn apply_to(&self, eq: &mut EqSettings) {
        if let Some(enabled) = self.enabled {
            eq.enabled = enabled;
        }
        if let Some(low) = self.low_gain_db {
            eq.low_gain_db = low;
        }
        if let Some(mid) = self.mid_gain_db {
            eq.mid_gain_db = mid;
        }
        if let Some(high) = self.high_gain_db {
            eq.high_gain_db = high;
        }
    }
}

/// Merge a partial EQ update into a channel and persist it through the core.
///
/// Unknown channels are rejected before any mutation. Numeric range validation
/// remains owned by [`Core::set_eq`].
pub fn apply_eq_patch(core: &Core, id: &str, patch: EqPatch) -> Result<(), CoreError> {
    let snapshot = core.snapshot();
    let channel = snapshot
        .settings
        .channels
        .get(id)
        .ok_or_else(|| CoreError::UnknownChannel(id.to_owned()))?;
    let mut eq = channel.eq.clone();
    patch.apply_to(&mut eq);
    core.set_eq(id, eq)
}

/// Normalize an output selection.
///
/// `None`, an empty string, `"none"`, or `"null"` clears the selected output.
/// Any other value is trimmed and kept as the physical device identifier.
pub fn normalize_output(raw: Option<&str>) -> Option<String> {
    let value = raw?.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("none") || value.eq_ignore_ascii_case("null")
    {
        None
    } else {
        Some(value.to_owned())
    }
}

/// Parameters for creating or updating a profile from CLI/MCP flags.
#[derive(Clone, Debug, Default)]
pub struct ProfileUpdate {
    pub id: String,
    pub name: Option<String>,
    pub executable: Option<String>,
    pub priority: Option<i32>,
    pub channel: Option<String>,
    pub volume: Option<f32>,
    pub low_gain_db: Option<f32>,
    pub mid_gain_db: Option<f32>,
    pub high_gain_db: Option<f32>,
    /// `None` keeps the existing output, `Some(None)` clears it.
    pub output: Option<Option<String>>,
}

/// Create or update a profile, preserving unspecified fields.
pub fn upsert_profile(core: &Core, update: ProfileUpdate) -> Result<Profile, CoreError> {
    let snapshot = core.snapshot();
    let existing = snapshot.settings.profiles.get(&update.id).cloned();
    let has_audio_changes = update.channel.is_some()
        || update.volume.is_some()
        || update.low_gain_db.is_some()
        || update.mid_gain_db.is_some()
        || update.high_gain_db.is_some()
        || update.output.is_some();
    let mut channels = existing
        .as_ref()
        .map(|profile| profile.channels.clone())
        .unwrap_or_default();

    if has_audio_changes {
        let channel_id = update
            .channel
            .clone()
            .or_else(|| {
                existing
                    .as_ref()
                    .and_then(|profile| profile.channels.keys().next().cloned())
            })
            .unwrap_or_else(|| "sound".into());
        let live = snapshot
            .settings
            .channels
            .get(&channel_id)
            .cloned()
            .ok_or_else(|| CoreError::UnknownChannel(channel_id.clone()))?;
        let mut target = channels
            .get(&channel_id)
            .cloned()
            .unwrap_or(ChannelSettings {
                volume: live.volume,
                muted: live.muted,
                eq: live.eq,
                output: live.output,
            });
        if let Some(volume) = update.volume {
            target.volume = volume;
        }
        if let Some(low) = update.low_gain_db {
            target.eq.low_gain_db = low;
        }
        if let Some(mid) = update.mid_gain_db {
            target.eq.mid_gain_db = mid;
        }
        if let Some(high) = update.high_gain_db {
            target.eq.high_gain_db = high;
        }
        if let Some(output) = update.output {
            target.output = normalize_output(output.as_deref());
        }
        channels.insert(channel_id, target);
    }

    let profile = Profile {
        id: update.id.clone(),
        name: update
            .name
            .or_else(|| existing.as_ref().map(|profile| profile.name.clone()))
            .unwrap_or_else(|| update.id.clone()),
        executable: match update.executable {
            Some(value) => normalize_output(Some(&value)),
            None => existing
                .as_ref()
                .and_then(|profile| profile.executable.clone()),
        },
        priority: update
            .priority
            .or_else(|| existing.as_ref().map(|profile| profile.priority))
            .unwrap_or(0),
        enabled: existing
            .as_ref()
            .map(|profile| profile.enabled)
            .unwrap_or(true),
        channels,
    };
    core.set_profile(profile.clone())?;
    Ok(profile)
}

/// Map a core error to a stable machine-readable code and message.
pub fn core_error_parts(error: &CoreError) -> (&'static str, String) {
    match error {
        CoreError::UnknownChannel(_) => ("unknown_channel", error.to_string()),
        CoreError::UnknownProfile(_) => ("unknown_profile", error.to_string()),
        CoreError::Invalid { .. } => ("invalid_argument", error.to_string()),
        CoreError::Io(_) | CoreError::Format(_) => ("configuration_error", error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cleanchannel_core::{ChannelSettings, Profile, Settings};
    use std::collections::BTreeMap;

    #[test]
    fn output_normalization_clears_empty_and_none() {
        assert_eq!(normalize_output(None), None);
        assert_eq!(normalize_output(Some("")), None);
        assert_eq!(normalize_output(Some("   ")), None);
        assert_eq!(normalize_output(Some("none")), None);
        assert_eq!(normalize_output(Some("NONE")), None);
        assert_eq!(normalize_output(Some("null")), None);
        assert_eq!(
            normalize_output(Some("  Speakers (USB)  ")),
            Some("Speakers (USB)".into())
        );
    }

    #[test]
    fn eq_patch_merges_into_existing_values_and_preserves_others() {
        let mut settings = Settings::default();
        settings.channels.get_mut("sound").unwrap().eq = EqSettings {
            enabled: false,
            low_gain_db: 1.0,
            mid_gain_db: 2.0,
            high_gain_db: 3.0,
        };
        let core = Core::new(settings, None);

        apply_eq_patch(
            &core,
            "sound",
            EqPatch {
                high_gain_db: Some(6.0),
                ..EqPatch::default()
            },
        )
        .unwrap();

        let eq = &core.snapshot().settings.channels["sound"].eq;
        assert!(!eq.enabled);
        assert_eq!(eq.low_gain_db, 1.0);
        assert_eq!(eq.mid_gain_db, 2.0);
        assert_eq!(eq.high_gain_db, 6.0);
    }

    #[test]
    fn eq_patch_rejects_unknown_channel_without_mutating_other_channels() {
        let core = Core::new(Settings::default(), None);
        let error = apply_eq_patch(
            &core,
            "missing",
            EqPatch {
                enabled: Some(false),
                ..EqPatch::default()
            },
        )
        .unwrap_err();

        assert!(matches!(error, CoreError::UnknownChannel(_)));
        assert!(core.snapshot().settings.channels["sound"].eq.enabled);
    }

    #[test]
    fn eq_patch_validation_still_happens_in_core() {
        let core = Core::new(Settings::default(), None);
        let error = apply_eq_patch(
            &core,
            "sound",
            EqPatch {
                low_gain_db: Some(99.0),
                ..EqPatch::default()
            },
        )
        .unwrap_err();

        assert!(matches!(error, CoreError::Invalid { .. }));
        assert_eq!(
            core.snapshot().settings.channels["sound"].eq.low_gain_db,
            0.0
        );
    }

    #[test]
    fn patch_deserialization_rejects_unknown_fields() {
        let error = serde_json::from_value::<EqPatch>(serde_json::json!({
            "low_gain_db": 1.0,
            "bogus": true
        }))
        .unwrap_err();
        assert!(error.to_string().contains("unknown field"));
    }

    #[test]
    fn patch_deserialization_accepts_short_aliases() {
        let patch: EqPatch = serde_json::from_value(serde_json::json!({
            "low": 1.0,
            "mid": -1.0,
            "high": 2.0
        }))
        .unwrap();
        assert_eq!(patch.low_gain_db, Some(1.0));
        assert_eq!(patch.mid_gain_db, Some(-1.0));
        assert_eq!(patch.high_gain_db, Some(2.0));
    }

    #[test]
    fn core_error_codes_are_stable() {
        let error = CoreError::UnknownChannel("x".into());
        assert_eq!(core_error_parts(&error).0, "unknown_channel");
        let error = CoreError::UnknownProfile("x".into());
        assert_eq!(core_error_parts(&error).0, "unknown_profile");
        let error = CoreError::Invalid {
            field: "volume".into(),
            message: "expected 0..=1".into(),
        };
        assert_eq!(core_error_parts(&error).0, "invalid_argument");
    }

    #[test]
    fn profile_settings_fixture_kind_is_constructible() {
        // Keeps the public core profile type exercised alongside the patch helpers.
        let profile = Profile {
            id: "game".into(),
            name: "Game".into(),
            executable: Some("game.exe".into()),
            priority: 0,
            enabled: true,
            channels: BTreeMap::<String, ChannelSettings>::new(),
        };
        assert_eq!(profile.id, "game");
    }
}
