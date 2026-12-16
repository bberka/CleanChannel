//! Command-line interface for the CleanChannel control plane.

use crate::load_core;
use crate::ops::{apply_eq_patch, normalize_output, upsert_profile, EqPatch, ProfileUpdate};
use anyhow::Context;
use clap::{Args, Parser, Subcommand};
use cleanchannel_core::Core;
use std::path::PathBuf;

/// CleanChannel local control CLI.
#[derive(Debug, Parser)]
#[command(
    name = "cleanchannel",
    version,
    about = "CleanChannel local control CLI (channels, profiles, API, MCP)"
)]
pub struct Cli {
    /// Explicit settings TOML path (defaults to the CleanChannel config dir).
    #[arg(long, global = true, value_name = "PATH")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Print the current shared state as JSON.
    Status,
    /// Enumerate physical WASAPI input and output devices.
    Devices,
    /// Set a channel volume in 0.0..=1.0.
    Volume {
        /// Channel id (for example `sound`, `chat`, `game`, `mic`).
        channel: String,
        /// New volume in 0.0..=1.0.
        volume: f32,
    },
    /// Set a channel mute flag.
    Mute {
        channel: String,
        /// `true` mutes the channel; `false` unmutes it.
        #[arg(
            default_value_t = true,
            default_missing_value = "true",
            num_args = 0..=1
        )]
        muted: bool,
    },
    /// Set or clear a channel output selection.
    Output {
        channel: String,
        /// Output device id. Omit, pass `none`, or use `--clear` to clear.
        output: Option<String>,
        /// Explicitly clear the selected output.
        #[arg(long, conflicts_with = "output")]
        clear: bool,
    },
    /// Update a channel three-band EQ.
    Eq {
        channel: String,
        /// Enable or disable channel EQ.
        #[arg(long)]
        enabled: Option<bool>,
        /// Low-band gain in dB (-24..=24).
        #[arg(long, alias = "low", allow_hyphen_values = true)]
        low_gain_db: Option<f32>,
        /// Mid-band gain in dB (-24..=24).
        #[arg(long, alias = "mid", allow_hyphen_values = true)]
        mid_gain_db: Option<f32>,
        /// High-band gain in dB (-24..=24).
        #[arg(long, alias = "high", allow_hyphen_values = true)]
        high_gain_db: Option<f32>,
    },
    /// Set the system-wide full-mute state.
    FullMute {
        #[arg(
            default_value_t = true,
            default_missing_value = "true",
            num_args = 0..=1
        )]
        muted: bool,
    },
    /// Set the system-wide full-off state.
    FullOff {
        #[arg(
            default_value_t = true,
            default_missing_value = "true",
            num_args = 0..=1
        )]
        off: bool,
    },
    /// Profile operations.
    Profile {
        #[command(subcommand)]
        command: ProfileCommand,
    },
    /// Start an audible test oscillator on a channel, or stop it with --off.
    Tone {
        channel: Option<String>,
        #[arg(long, conflicts_with = "channel")]
        off: bool,
    },
    /// Enable or disable opt-in microphone preview to the mic channel output.
    MicPreview {
        #[arg(
            default_value_t = true,
            default_missing_value = "true",
            num_args = 0..=1
        )]
        enabled: bool,
    },
    /// Serve the loopback HTTP API, physical audio engine, and automation.
    Serve,
    /// Serve MCP over stdio.
    Mcp,
}

#[derive(Debug, Subcommand)]
pub enum ProfileCommand {
    /// Activate a profile by id.
    Apply { id: String },
    /// Create or update a profile, optionally with channel/EQ values.
    Save {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        executable: Option<String>,
        #[arg(long)]
        priority: Option<i32>,
        #[arg(long)]
        channel: Option<String>,
        #[arg(long)]
        volume: Option<f32>,
        #[arg(long, alias = "low", allow_hyphen_values = true)]
        low_gain_db: Option<f32>,
        #[arg(long, alias = "mid", allow_hyphen_values = true)]
        mid_gain_db: Option<f32>,
        #[arg(long, alias = "high", allow_hyphen_values = true)]
        high_gain_db: Option<f32>,
        #[arg(long, conflicts_with = "clear_output")]
        output: Option<String>,
        #[arg(long)]
        clear_output: bool,
    },
    /// Remove a profile by id.
    Remove { id: String },
}

/// Convert CLI EQ flags into a partial EQ patch.
pub fn eq_patch_from_flags(args: &EqArgs) -> EqPatch {
    EqPatch {
        enabled: args.enabled,
        low_gain_db: args.low_gain_db,
        mid_gain_db: args.mid_gain_db,
        high_gain_db: args.high_gain_db,
    }
}

/// Flattened EQ arguments used by [`eq_patch_from_flags`].
#[derive(Debug, Clone, Default, Args)]
pub struct EqArgs {
    pub enabled: Option<bool>,
    pub low_gain_db: Option<f32>,
    pub mid_gain_db: Option<f32>,
    pub high_gain_db: Option<f32>,
}

fn print_snapshot(core: &Core) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(&core.snapshot())?);
    Ok(())
}

/// Execute a parsed CLI invocation.
pub async fn run(cli: Cli) -> anyhow::Result<()> {
    let core = load_core(cli.config)?;

    match cli.command {
        Command::Status => print_snapshot(&core)?,
        Command::Devices => {
            let devices = cleanchannel_audio::enumerate_devices()
                .context("physical device enumeration failed")?;
            println!("{}", serde_json::to_string_pretty(&devices)?);
        }
        Command::Volume { channel, volume } => {
            core.set_volume(&channel, volume)
                .with_context(|| format!("failed to set volume for channel `{channel}`"))?;
            print_snapshot(&core)?;
        }
        Command::Mute { channel, muted } => {
            core.set_mute(&channel, muted)
                .with_context(|| format!("failed to set mute for channel `{channel}`"))?;
            print_snapshot(&core)?;
        }
        Command::Output {
            channel,
            output,
            clear,
        } => {
            let value = if clear {
                None
            } else {
                normalize_output(output.as_deref())
            };
            core.set_output(&channel, value)
                .with_context(|| format!("failed to set output for channel `{channel}`"))?;
            print_snapshot(&core)?;
        }
        Command::Eq {
            channel,
            enabled,
            low_gain_db,
            mid_gain_db,
            high_gain_db,
        } => {
            let args = EqArgs {
                enabled,
                low_gain_db,
                mid_gain_db,
                high_gain_db,
            };
            apply_eq_patch(&core, &channel, eq_patch_from_flags(&args))
                .with_context(|| format!("failed to update EQ for channel `{channel}`"))?;
            print_snapshot(&core)?;
        }
        Command::FullMute { muted } => {
            core.set_full_mute(muted)?;
            print_snapshot(&core)?;
        }
        Command::FullOff { off } => {
            core.set_full_off(off)?;
            print_snapshot(&core)?;
        }
        Command::Tone { channel, off } => {
            let target = if off {
                None
            } else {
                Some(channel.ok_or_else(|| anyhow::anyhow!("specify a channel or --off"))?)
            };
            core.set_test_channel(target)
                .context("failed to update test tone")?;
            print_snapshot(&core)?;
        }
        Command::MicPreview { enabled } => {
            core.set_preview_mic(enabled)?;
            print_snapshot(&core)?;
        }
        Command::Profile { command } => match command {
            ProfileCommand::Apply { id } => {
                core.activate_profile(&id)
                    .with_context(|| format!("failed to activate profile `{id}`"))?;
                print_snapshot(&core)?;
            }
            ProfileCommand::Save {
                id,
                name,
                executable,
                priority,
                channel,
                volume,
                low_gain_db,
                mid_gain_db,
                high_gain_db,
                output,
                clear_output,
            } => {
                let output = if clear_output {
                    Some(None)
                } else {
                    output.map(|value| normalize_output(Some(&value)))
                };
                upsert_profile(
                    &core,
                    ProfileUpdate {
                        id: id.clone(),
                        name,
                        executable,
                        priority,
                        channel,
                        volume,
                        low_gain_db,
                        mid_gain_db,
                        high_gain_db,
                        output,
                    },
                )
                .with_context(|| format!("failed to save profile `{id}`"))?;
                print_snapshot(&core)?;
            }
            ProfileCommand::Remove { id } => {
                core.remove_profile(&id)
                    .with_context(|| format!("failed to remove profile `{id}`"))?;
                print_snapshot(&core)?;
            }
        },
        Command::Serve => {
            let engine = cleanchannel_audio::AudioEngine::new(core.clone());
            let audio_started = match engine.start() {
                Ok(()) => true,
                Err(error) => {
                    tracing::warn!(%error, "audio engine unavailable; serving control plane only");
                    core.set_audio_state(false, format!("Audio unavailable: {error}"));
                    false
                }
            };
            let automation = cleanchannel_automation::Automation::new(core.clone());
            if let Err(error) = automation.start() {
                tracing::warn!(%error, "automation unavailable");
            }
            let result = crate::api::serve(core.clone()).await;
            automation.stop();
            if audio_started {
                engine.stop();
            }
            result?;
        }
        Command::Mcp => {
            crate::mcp::serve_stdio(core).await?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(std::iter::once("cleanchannel").chain(args.iter().copied()))
            .expect("CLI arguments should parse")
    }

    #[test]
    fn parses_all_required_subcommands() {
        let cli = parse(&["status"]);
        assert!(matches!(cli.command, Command::Status));

        let cli = parse(&["volume", "sound", "0.4"]);
        match cli.command {
            Command::Volume { channel, volume } => {
                assert_eq!(channel, "sound");
                assert!((volume - 0.4).abs() < f32::EPSILON);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let cli = parse(&["mute", "chat", "true"]);
        assert!(matches!(cli.command, Command::Mute { muted: true, .. }));

        let cli = parse(&["mute", "chat"]);
        assert!(matches!(cli.command, Command::Mute { muted: true, .. }));

        let cli = parse(&["mute", "chat", "false"]);
        assert!(matches!(cli.command, Command::Mute { muted: false, .. }));

        let cli = parse(&["output", "game", "Speakers"]);
        match cli.command {
            Command::Output {
                channel,
                output,
                clear,
            } => {
                assert_eq!(channel, "game");
                assert_eq!(output.as_deref(), Some("Speakers"));
                assert!(!clear);
            }
            other => panic!("unexpected command: {other:?}"),
        }

        let cli = parse(&["output", "game", "--clear"]);
        assert!(matches!(cli.command, Command::Output { clear: true, .. }));

        let cli = parse(&["eq", "sound", "--enabled", "false", "--high", "2.5"]);
        match cli.command {
            Command::Eq {
                channel,
                enabled,
                high_gain_db,
                ..
            } => {
                assert_eq!(channel, "sound");
                assert_eq!(enabled, Some(false));
                assert_eq!(high_gain_db, Some(2.5));
            }
            other => panic!("unexpected command: {other:?}"),
        }

        assert!(matches!(
            parse(&["full-mute", "true"]).command,
            Command::FullMute { muted: true }
        ));
        assert!(matches!(
            parse(&["full-off", "true"]).command,
            Command::FullOff { off: true }
        ));
        assert!(matches!(
            parse(&["full-off", "false"]).command,
            Command::FullOff { off: false }
        ));
        assert!(matches!(
            parse(&["profile", "apply", "game"]).command,
            Command::Profile {
                command: ProfileCommand::Apply { .. }
            }
        ));
        assert!(matches!(parse(&["serve"]).command, Command::Serve));
        assert!(matches!(parse(&["mcp"]).command, Command::Mcp));
        assert!(matches!(parse(&["devices"]).command, Command::Devices));
    }

    #[test]
    fn parses_global_config_option_before_or_after_subcommand() {
        for args in [
            vec!["--config", "state.toml", "status"],
            vec!["status", "--config", "state.toml"],
        ] {
            let cli = parse(&args);
            assert_eq!(
                cli.config.as_deref(),
                Some(std::path::Path::new("state.toml"))
            );
        }
    }

    #[test]
    fn rejects_invalid_volume_arguments_at_parse_time() {
        let error = Cli::try_parse_from(["cleanchannel", "volume", "sound", "abc"])
            .expect_err("non-numeric volume must fail");
        assert_eq!(error.kind(), clap::error::ErrorKind::ValueValidation);
    }

    #[test]
    fn rejects_conflicting_output_and_clear() {
        let result =
            Cli::try_parse_from(["cleanchannel", "output", "sound", "Speakers", "--clear"]);
        assert!(result.is_err());
    }

    #[test]
    fn parses_negative_eq_gains_for_eq_and_profiles() {
        match parse(&["eq", "sound", "--mid", "-2.5"]).command {
            Command::Eq { mid_gain_db, .. } => assert_eq!(mid_gain_db, Some(-2.5)),
            other => panic!("unexpected command: {other:?}"),
        }
        match parse(&[
            "profile",
            "save",
            "game",
            "--channel",
            "sound",
            "--low",
            "-3",
            "--mid",
            "-2",
            "--high",
            "4",
        ])
        .command
        {
            Command::Profile {
                command:
                    ProfileCommand::Save {
                        low_gain_db,
                        mid_gain_db,
                        high_gain_db,
                        ..
                    },
            } => {
                assert_eq!(low_gain_db, Some(-3.0));
                assert_eq!(mid_gain_db, Some(-2.0));
                assert_eq!(high_gain_db, Some(4.0));
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }
}
