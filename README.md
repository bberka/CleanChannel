# CleanChannel

CleanChannel is a Windows-first audio control application built entirely in Rust. Its GPUI desktop, CLI, loopback HTTP API, MCP stdio server, global shortcuts, and focused-profile automation share one persistent control plane.

> **MVP status:** this is a working **Lite-mode** physical-endpoint control and processing host. It does **not** install virtual audio devices, capture arbitrary application audio, or provide per-application virtual-channel routing. A signed virtual endpoint layer is future work.

## What works

- Native **GPUI 0.3** desktop with Dashboard, Channels, Devices, Profiles, and Settings.
- Physical WASAPI device enumeration (outputs and inputs).
- Real physical output streams with:
  - per-channel volume, mute, and three-band EQ (low shelf, peaking mid, high shelf);
  - smooth gain changes and immediate mute/full-mute/full-off silence;
  - an audible **test tone** per channel that demonstrates the channel's gain/mute/EQ path;
  - **opt-in** default-microphone preview routed through the Mic channel.
- Persistent Sound, Chat, Game, and Mic settings stored as local TOML.
- Focused-executable **auto EQ/profile activation** with debounce and priority selection.
- System-wide global recovery shortcuts (`Ctrl+Shift+M` full mute, `Ctrl+Shift+O` full off).
- **CLI**, **loopback HTTP API** (`127.0.0.1:47831`), and **MCP over stdio** exposing the same channels, EQ, profiles, and devices.
- No account, cloud service, or network dependency for local control/audio.

## Build and run

Requires Rust 1.88+ and Windows platform build tools.

```powershell
# Desktop host (starts audio, automation, and the loopback API)
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-gpui

# CLI control
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- status
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- devices
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- volume sound 0.45
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- eq sound --low 4 --mid -1 --high 3
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- tone sound
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- tone --off
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- mic-preview true
```

### Auto-EQ profile example

```powershell
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- `
  profile save game --name "Game Focus" --executable game.exe --priority 10 `
  --channel sound --volume 0.6 --low 6 --mid -2 --high 3
```

When `game.exe` is the foreground process, the running host applies that profile to the `sound` channel within about half a second. Profile scope is the whole channel bus in Lite mode; it is not isolated per application.

### HTTP and MCP

```powershell
# Headless host: audio engine + automation + API (use when the desktop is not running)
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- serve

# MCP server over stdio for agents
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- mcp
```

API endpoints: `/health`, `/v1/state`, `/v1/devices`, `/v1/channels/{id}/volume|mute|output|eq`, `/v1/full-mute`, `/v1/full-off`, `/v1/tone`, `/v1/mic-preview`, `/v1/profiles`, `/v1/profiles/{id}/apply`.

MCP tools: `state`, `devices`, `set_volume`, `set_mute`, `set_output`, `set_eq`, `full_mute`, `full_off`, `apply_profile`, `save_profile`, `remove_profile`, `set_tone`, `mic_preview`.

Use `--config <path>` on CLI/MCP commands for an isolated settings file.

## MVP limitations

- **No virtual endpoints and no application audio capture.** Physical-endpoint mode cannot route Spotify/Discord/games into independent `CleanChannel Sound/Chat/Game` devices. The audible channel path is the built-in test tone; mic preview uses the default microphone.
- **One audio host at a time.** The host takes a loopback ownership lock; a second host reports unavailable audio while its controls still work.
- **Cross-process control uses shared TOML reload**, not a transactional IPC daemon. Changes are picked up by the running host within ~100–250 ms; concurrent writers are last-write-wins.
- **No tray icon or close-to-tray.** Closing the GPUI window stops the desktop host.
- **Mic preview** requires the default input/output sample rates to match and an F32 default input format; otherwise it reports unavailable.
- **No profile restore policy yet.** A matching profile stays active until another profile is activated.
- Hardware listening validation of tone/EQ and device unplug/replug remains an interactive check; DSP math and stream startup are covered by tests/smoke checks.

## Verification

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File eng\verify.ps1 -Configuration Release
```

The script runs `cargo fmt --check`, workspace Clippy with warnings denied, all tests, and a release build.

## Architecture

```text
GPUI desktop ─┐
CLI ──────────┤
Loopback API ─┼── shared Rust core (TOML + file-change reload)
MCP / agents ─┤              │
Shortcuts ────┼── automation └── physical WASAPI engine (CPAL)
Focus monitor ┘                    ├── test-tone channel DSP
                                   └── opt-in mic preview
```

See [architecture](docs/architecture.md), [domain language](CONTEXT.md), and [ADR-0006](docs/adr/0006-rust-native-control-plane.md).

## License

The public core is licensed under [Apache License 2.0](LICENSE). See [NOTICE](NOTICE). No Pro implementation, production licensing service, or signing secrets are included.
