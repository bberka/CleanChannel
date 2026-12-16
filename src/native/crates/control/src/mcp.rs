//! Model Context Protocol server over stdio.
use crate::ops::{apply_eq_patch, normalize_output, upsert_profile, EqPatch, ProfileUpdate};
use cleanchannel_core::Core;
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router, ErrorData, ServerHandler, ServiceExt,
};
use serde::Deserialize;

#[derive(Clone)]
pub struct CleanChannelMcp {
    core: Core,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "tool_handler macro accesses this router field")
    )]
    tool_router: ToolRouter<Self>,
}

impl CleanChannelMcp {
    pub fn new(core: Core) -> Self {
        Self {
            core,
            tool_router: Self::tool_router(),
        }
    }
    fn refresh(&self) {
        let _ = self.core.reload_if_changed();
    }
    fn snapshot(&self) -> String {
        serde_json::to_string_pretty(&self.core.snapshot())
            .unwrap_or_else(|error| format!("{{\"error\":\"{error}\"}}"))
    }
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChannelVolume {
    pub channel: String,
    pub volume: f32,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChannelMute {
    pub channel: String,
    pub muted: bool,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChannelOutput {
    pub channel: String,
    pub output: Option<String>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChannelEq {
    pub channel: String,
    pub enabled: Option<bool>,
    pub low_gain_db: Option<f32>,
    pub mid_gain_db: Option<f32>,
    pub high_gain_db: Option<f32>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct Enabled {
    pub enabled: bool,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProfileId {
    pub id: String,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ToneInput {
    pub channel: Option<String>,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProfileSave {
    pub id: String,
    pub name: Option<String>,
    pub executable: Option<String>,
    pub priority: Option<i32>,
    pub channel: Option<String>,
    pub volume: Option<f32>,
    pub low_gain_db: Option<f32>,
    pub mid_gain_db: Option<f32>,
    pub high_gain_db: Option<f32>,
    pub output: Option<String>,
    pub clear_output: Option<bool>,
}

fn invalid(error: impl std::fmt::Display) -> ErrorData {
    ErrorData::invalid_params(error.to_string(), None)
}

#[tool_router]
impl CleanChannelMcp {
    #[tool(description = "Read CleanChannel channels, runtime, and profile state")]
    fn state(&self) -> String {
        self.refresh();
        self.snapshot()
    }
    #[tool(description = "Enumerate physical WASAPI input and output devices")]
    fn devices(&self) -> Result<String, ErrorData> {
        let devices = cleanchannel_audio::enumerate_devices().map_err(invalid)?;
        serde_json::to_string_pretty(&devices).map_err(invalid)
    }
    #[tool(description = "Set a channel volume from 0.0 to 1.0")]
    fn set_volume(
        &self,
        Parameters(request): Parameters<ChannelVolume>,
    ) -> Result<String, ErrorData> {
        self.refresh();
        self.core
            .set_volume(&request.channel, request.volume)
            .map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Mute or unmute a channel")]
    fn set_mute(&self, Parameters(request): Parameters<ChannelMute>) -> Result<String, ErrorData> {
        self.refresh();
        self.core
            .set_mute(&request.channel, request.muted)
            .map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Select a physical output device ID, or null for the default")]
    fn set_output(
        &self,
        Parameters(request): Parameters<ChannelOutput>,
    ) -> Result<String, ErrorData> {
        self.refresh();
        self.core
            .set_output(
                &request.channel,
                normalize_output(request.output.as_deref()),
            )
            .map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Update enabled, low, mid, or high EQ values for a channel")]
    fn set_eq(&self, Parameters(request): Parameters<ChannelEq>) -> Result<String, ErrorData> {
        self.refresh();
        apply_eq_patch(
            &self.core,
            &request.channel,
            EqPatch {
                enabled: request.enabled,
                low_gain_db: request.low_gain_db,
                mid_gain_db: request.mid_gain_db,
                high_gain_db: request.high_gain_db,
            },
        )
        .map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Set full mute for every processed channel")]
    fn full_mute(&self, Parameters(request): Parameters<Enabled>) -> Result<String, ErrorData> {
        self.refresh();
        self.core.set_full_mute(request.enabled).map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Turn all audio off or restore audio")]
    fn full_off(&self, Parameters(request): Parameters<Enabled>) -> Result<String, ErrorData> {
        self.refresh();
        self.core.set_full_off(request.enabled).map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Apply a saved channel and EQ profile by ID")]
    fn apply_profile(
        &self,
        Parameters(request): Parameters<ProfileId>,
    ) -> Result<String, ErrorData> {
        self.refresh();
        self.core.activate_profile(&request.id).map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Create or update a profile and optional channel/EQ values")]
    fn save_profile(
        &self,
        Parameters(request): Parameters<ProfileSave>,
    ) -> Result<String, ErrorData> {
        self.refresh();
        let output = if request.clear_output.unwrap_or(false) {
            Some(None)
        } else {
            request.output.map(|value| normalize_output(Some(&value)))
        };
        upsert_profile(
            &self.core,
            ProfileUpdate {
                id: request.id,
                name: request.name,
                executable: request.executable,
                priority: request.priority,
                channel: request.channel,
                volume: request.volume,
                low_gain_db: request.low_gain_db,
                mid_gain_db: request.mid_gain_db,
                high_gain_db: request.high_gain_db,
                output,
            },
        )
        .map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Remove a saved profile by ID")]
    fn remove_profile(
        &self,
        Parameters(request): Parameters<ProfileId>,
    ) -> Result<String, ErrorData> {
        self.refresh();
        self.core.remove_profile(&request.id).map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Start a test tone on sound/chat/game or stop it with null")]
    fn set_tone(&self, Parameters(request): Parameters<ToneInput>) -> Result<String, ErrorData> {
        self.refresh();
        self.core
            .set_test_channel(request.channel)
            .map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Enable or disable opt-in microphone preview")]
    fn mic_preview(&self, Parameters(request): Parameters<Enabled>) -> Result<String, ErrorData> {
        self.refresh();
        self.core
            .set_preview_mic(request.enabled)
            .map_err(invalid)?;
        Ok(self.snapshot())
    }
}

#[tool_handler]
impl ServerHandler for CleanChannelMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions("Control local CleanChannel physical audio channels and profiles. Virtual endpoints are not available in Lite mode.")
    }
}

pub async fn serve_stdio(core: Core) -> anyhow::Result<()> {
    let service = CleanChannelMcp::new(core)
        .serve(rmcp::transport::stdio())
        .await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cleanchannel_core::Settings;
    #[test]
    fn exposes_real_audio_control_tools() {
        let server = CleanChannelMcp::new(Core::new(Settings::default(), None));
        let names = server
            .tool_router
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string())
            .collect::<Vec<_>>();
        for name in [
            "state",
            "devices",
            "set_volume",
            "set_mute",
            "set_output",
            "set_eq",
            "full_mute",
            "full_off",
            "apply_profile",
            "save_profile",
            "remove_profile",
            "set_tone",
            "mic_preview",
        ] {
            assert!(names.contains(&name.to_owned()));
        }
    }
}
