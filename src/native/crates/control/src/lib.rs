//! Local control surfaces for CleanChannel.
//!
//! The CLI, loopback HTTP API, and MCP stdio server all operate on the same
//! shared [`cleanchannel_core::Core`] state.

pub mod api;
pub mod cli;
pub mod mcp;
pub mod ops;

use cleanchannel_core::{Core, CoreError, Settings};
use std::fs;
use std::path::PathBuf;

/// Environment variable that selects an explicit settings TOML path.
///
/// This keeps tests and isolated automation profiles separate from the user's
/// default CleanChannel configuration directory.
pub const CONFIG_ENV: &str = "CLEANCHANNEL_CONFIG";

/// Resolve the configuration path for a command line override or the
/// environment variable.
pub fn resolve_config_path(explicit: Option<PathBuf>) -> Option<PathBuf> {
    if explicit.is_some() {
        return explicit;
    }
    std::env::var_os(CONFIG_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Load the shared core from an optional explicit configuration path.
///
/// When no path is resolved, the platform configuration directory is used via
/// [`Core::load`]. When a path is supplied, a missing file starts from default
/// settings and is created on the first persisted mutation.
pub fn load_core(path: Option<PathBuf>) -> Result<Core, CoreError> {
    let path = resolve_config_path(path);
    match path {
        None => Core::load(),
        Some(path) => {
            let settings = if path.exists() {
                toml::from_str(&fs::read_to_string(&path)?)?
            } else {
                Settings::default()
            };
            Ok(Core::new(settings, Some(path)))
        }
    }
}

/// Return a display-safe representation of an optional path.
pub fn display_config_path(path: Option<PathBuf>) -> Option<String> {
    path.map(|path| path.display().to_string())
}
