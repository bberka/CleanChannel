# CleanChannel architecture

## Scope

CleanChannel is a Windows-only, Rust-native application. GPUI owns the desktop, and a shared control plane owns validated configuration and runtime state. The physical WASAPI path is the MVP; virtual render/capture endpoints require a future driver.

## Crates

- `cleanchannel-core`: channel/profile models, settings validation, atomic persistence, runtime state, and focused-profile selection.
- `cleanchannel-audio`: physical endpoint enumeration, stream ownership, deterministic gain/mute/EQ processing, and device health.
- `cleanchannel-gpui`: desktop controls and runtime presentation.
- `cleanchannel-control`: CLI, loopback-only JSON HTTP API, and MCP stdio server.
- `cleanchannel-automation`: global key registration, foreground executable detection, and profile activation.

Every control surface uses the core state and validation rather than a separate settings implementation.

## Real-time boundary

The audio callback reads immutable settings snapshots and applies gain, mute, and EQ. It must not allocate, block, log, perform file or network I/O, access account state, or call UI code. Device errors become health state outside the callback. Full mute silences all processed channels; full off/restore provides the explicit recovery control.

## Lite mode and its limit

The MVP uses physical endpoints. It can prove device selection, output processing, EQ, persistence, CLI/API/MCP control, shortcuts, and focus-triggered profiles. It cannot expose `CleanChannel Sound`, `CleanChannel Chat`, or a processed virtual microphone to other applications.

A future Full mode will use stable virtual endpoints supplied by a thin Windows driver. Endpoint installation/removal must never be triggered by game launches or profile changes.

## Automation

Global shortcuts toggle full mute and full off. Registration conflicts are surfaced without terminating the application. A modest foreground-window poll resolves the executable, debounces changes, and activates matching profiles through the core. Profile scope is bus-wide in Lite mode: several applications using the same processed output may receive the same EQ.

## Local control

HTTP binds to `127.0.0.1` only and uses validated JSON requests. MCP uses stdio and exposes real tools for reading state and changing channels/profiles. Neither mechanism requires an account or cloud service. Local audio remains available when other control surfaces stop.

## Future boundary

The original hybrid design is retained as [ADR-0001](adr/0001-hybrid-windows-audio-stack.md) for historical context. [ADR-0006](adr/0006-rust-native-control-plane.md) supersedes its UI/control-language choice. Stable channel slots ([ADR-0002](adr/0002-stable-channel-slots.md)) and focused profiles ([ADR-0004](adr/0004-focused-profiles-and-best-effort-app-routing.md)) remain applicable.
