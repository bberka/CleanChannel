# CleanChannel roadmap

Each phase must leave a working, honestly documented build.

## MVP: Rust Lite mode

- [x] Replace the Avalonia control-plane demo with a Rust workspace.
- [x] Persistent Sound, Chat, Game, and Mic channel settings.
- [ ] GPUI desktop and CLI, loopback HTTP API, and MCP control boundary (integration pending).
- [ ] System-wide full-mute and full-off/restore shortcuts (integration pending).
- [x] Focused-executable profile selection.
- [ ] Physical output enumeration and real WASAPI processing (verification pending).
- [ ] Audible per-channel gain/mute/EQ validation on hardware.
- [ ] Microphone capture and safe sidetone.
- [ ] Device disconnect/reconnect recovery.
- [ ] GPUI tray, single-instance, and close-to-tray behavior.
- [ ] Live multi-process synchronization between CLI and a running desktop.

Checkpoint: a user can process physical audio and control the same running application through the desktop, CLI, API, agents, and shortcuts.

## Full-mode endpoint spike

- [ ] One virtual render endpoint and one virtual microphone endpoint.
- [ ] Thin driver transport to the Rust audio host.
- [ ] Install/uninstall and device-loss recovery.
- [ ] Test-signed development package.
- [ ] Latency, glitch, and crash tests.

Rust/GPUI does not replace this Windows driver work.

## Channels and verification

- [ ] Stable virtual channel-slot pool and user-defined mappings.
- [ ] Audio-session endpoint verification (`WrongEndpoint`, `WaitingForAudio`, and `EndpointUnavailable`).
- [ ] Best-effort application endpoint assignment with manual instructions.
- [ ] Focused-profile scopes and explicit restore policies.
- [ ] Initial Discord and game verification targets.

## Product baseline

- [ ] Preset import/export.
- [ ] Windows volume synchronization.
- [ ] Microphone processing and safe sidetone controls.
- [ ] Diagnostics and support bundles.
- [ ] Installer, upgrades, and rollback.

## Pro and release

- [ ] Optional isolated Pro extension process; core audio works without it.
- [ ] Deterministic processing before AI noise cancellation.
- [ ] Signed driver and application packages.
- [ ] Windows support matrix, privacy documentation, and third-party notices.

## Explicitly excluded from the MVP

- Claims that Lite mode provides virtual application routing.
- Silent forced application routing or dynamic driver installation.
- Website-tab audio routing without a browser integration.
- Cloud-required configuration or account checks in the audio path.
- Production billing/licensing claims.
