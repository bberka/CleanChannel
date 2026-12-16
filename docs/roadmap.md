# CleanChannel roadmap

Each phase must leave a working, honestly documented build.

## MVP: Rust Lite mode

- [x] Replace the Avalonia control-plane demo with a Rust workspace.
- [x] Persistent Sound, Chat, Game, and Mic channel settings.
- [x] Native GPUI desktop.
- [x] CLI, loopback HTTP API, and MCP stdio control boundary.
- [x] System-wide full-mute and full-off/restore shortcuts.
- [x] Focused-executable profile selection and live auto-EQ swap.
- [x] Physical output/input enumeration and physical WASAPI output stream.
- [x] Per-channel test tone through gain, mute, and three-band EQ.
- [x] Opt-in default-microphone preview implementation.
- [x] Cross-process control via atomic TOML reload (last-write-wins).
- [x] Device-unavailable retry path in the audio monitor.
- [ ] Human listening validation of tone/EQ and live device unplug/replug check.
- [ ] Safe sidetone and microphone noise processing.
- [ ] GPUI tray, close-to-tray, and single desktop instance UI.
- [ ] Transactional daemon IPC and concurrent-writer conflict handling.

Checkpoint: users can control physical-endpoint channel processing from the desktop, CLI, HTTP API, MCP, and shortcuts, with focused profiles swapping EQ automatically.

## Full-mode endpoint spike

- [ ] One virtual render endpoint and one virtual microphone endpoint.
- [ ] Thin driver transport to the Rust audio host.
- [ ] Install/uninstall and device-loss recovery.
- [ ] Test-signed development package.
- [ ] Latency, glitch, and crash tests.

Rust/GPUI does not replace this Windows driver work.

## Channels and verification

- [ ] Stable virtual channel-slot pool and user-defined mappings.
- [ ] Application/system audio capture into channel buses.
- [ ] Audio-session endpoint verification (`WrongEndpoint`, `WaitingForAudio`, and `EndpointUnavailable`).
- [ ] Best-effort application endpoint assignment with manual instructions.
- [ ] Focused-profile scopes, restore policies, and application verification.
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
