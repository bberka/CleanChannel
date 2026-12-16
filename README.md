# CleanChannel

CleanChannel is a Windows-first audio control application built entirely in Rust. Its GPUI desktop, CLI, loopback HTTP API, MCP tools, global shortcuts, and profile automation share one persistent control plane.

> **MVP status:** the application processes audio on physical WASAPI endpoints. It does **not** install virtual audio devices or provide arbitrary per-application virtual-channel routing. A signed virtual endpoint layer is future work.

## MVP

- Native GPUI desktop with Dashboard, Channels, Devices, Profiles, and Settings.
- Physical output-device enumeration and a real WASAPI audio stream.
- Per-channel volume, mute, three-band EQ, output selection, and recovery controls.
- Persistent Sound, Chat, Game, and Mic channel settings.
- Focused-executable profile activation and configurable system-wide shortcuts.
- CLI and JSON HTTP control of the same state.
- MCP over stdio for agent-driven control.
- No account or cloud dependency for local audio.

## Build and run

Requires Rust 1.88 or newer and Windows platform build tools.

```powershell
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-gpui
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- status
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- serve
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- mcp
```

The API listens only on `127.0.0.1:47831`. Settings are stored as TOML in the current user's CleanChannel configuration directory.

## Verification

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File eng\verify.ps1 -Configuration Release
```

This checks formatting and Clippy, and builds/tests the complete Rust workspace. Audible output, device removal, and global hotkey registration require an interactive Windows session; unit tests do not prove those hardware behaviors.

## Architecture

```text
GPUI desktop ─┐
CLI ──────────┤
Loopback API ─┼── shared Rust control plane ── physical WASAPI audio engine
MCP / agents ─┤              │
Shortcuts ────┤              └── persistent channels / profiles / automation
Focus monitor ┘
```

The virtual endpoint layer remains a separate future Windows driver. See [the architecture](docs/architecture.md), [domain language](CONTEXT.md), and [ADR-0006](docs/adr/0006-rust-native-control-plane.md).

## License

The public core is licensed under [Apache License 2.0](LICENSE). See [NOTICE](NOTICE). No Pro implementation, production licensing service, or signing secrets are included.
