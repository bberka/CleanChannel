//! Model Context Protocol server over stdio.
use crate::ops::{apply_eq_patch, normalize_output, EqPatch};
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
    #[cfg_attr(not(test), expect(dead_code, reason = "tool_handler macro accesses this router field"))]
    tool_router: ToolRouter<Self>,
}
impl CleanChannelMcp {
    pub fn new(core: Core) -> Self {
        Self {
            core,
            tool_router: Self::tool_router(),
        }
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

fn invalid(error: impl std::fmt::Display) -> ErrorData {
    ErrorData::invalid_params(error.to_string(), None)
}

#[tool_router]
impl CleanChannelMcp {
    #[tool(description = "Read CleanChannel channels, runtime, and profile state")]
    fn state(&self) -> String {
        self.snapshot()
    }
    #[tool(description = "Set a channel volume from 0.0 to 1.0")]
    fn set_volume(
        &self,
        Parameters(request): Parameters<ChannelVolume>,
    ) -> Result<String, ErrorData> {
        self.core
            .set_volume(&request.channel, request.volume)
            .map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Mute or unmute a channel")]
    fn set_mute(&self, Parameters(request): Parameters<ChannelMute>) -> Result<String, ErrorData> {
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
        self.core.set_full_mute(request.enabled).map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Turn all audio off or restore audio")]
    fn full_off(&self, Parameters(request): Parameters<Enabled>) -> Result<String, ErrorData> {
        self.core.set_full_off(request.enabled).map_err(invalid)?;
        Ok(self.snapshot())
    }
    #[tool(description = "Apply a saved channel and EQ profile by ID")]
    fn apply_profile(
        &self,
        Parameters(request): Parameters<ProfileId>,
    ) -> Result<String, ErrorData> {
        self.core.activate_profile(&request.id).map_err(invalid)?;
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
            "set_volume",
            "set_mute",
            "set_output",
            "set_eq",
            "full_mute",
            "full_off",
            "apply_profile",
        ] {
            assert!(names.contains(&name.to_owned()));
        }
    }
}
