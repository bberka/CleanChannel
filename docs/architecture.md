# CleanChannel architecture

## Scope

CleanChannel is a Windows-only, Rust-native application. GPUI owns the desktop, and a shared core owns validated configuration and runtime state. The current MVP is physical-endpoint Lite mode; virtual render/capture endpoints require a future Windows driver.

## Crates

- `cleanchannel-core`: channel/profile models, validation, atomic TOML persistence, file-change reload, runtime state, focused-profile selection.
- `cleanchannel-audio`: CPAL/WASAPI physical device enumeration, output/capture stream ownership, per-channel three-band EQ/gain/mute DSP, audible test oscillator, opt-in mic preview, routing rebuild retry.
- `cleanchannel-gpui`: GPUI desktop controls. It owns the default audio host, starts automation, and hosts the loopback API while running.
- `cleanchannel-control`: CLI, loopback-only Axum JSON API, and `rmcp` MCP stdio server. Its `serve` command is the headless audio+automation+API host.
- `cleanchannel-automation`: `global-hotkey` registration in a Win32 message-pumping thread, foreground executable detection via Win32, debounced profile activation.

All control surfaces use `cleanchannel-core` validation rather than separate settings implementations.

## Control and cross-process state

`Core` stores settings in TOML and tracks a file fingerprint. Every mutation atomically writes the file and notifies in-process observers. A long-running host calls `reload_if_changed()` on its monitor/poll loop (and `snapshot()` performs a best-effort reload), so CLI, API, MCP, and automation changes converge on the running host within ~100–250 ms.

This MVP deliberately uses shared-file reload instead of a transactional daemon IPC protocol. Concurrent writers are last-write-wins, and runtime-only health fields remain local to the host.

Full mute and full off are persisted safety flags so a CLI/MCP/hotkey process can engage them and the running audio host observes them. The audio callback itself never reads files: it reads the in-memory `ArcSwap<Snapshot>` updated by the core observer.

One audio host at a time holds a loopback ownership lock on port `47832`. A second host reports audio unavailable while its control state still works.

## Real-time boundary

The output callback loads an immutable `ArcSwap` snapshot and runs preallocated bus processors. It performs no allocation, blocking, file/network I/O, logging, UI calls, or account checks. EQ coefficients are only recomputed when EQ values change; gain changes are smoothed; mute/full-mute/full-off silence immediately. Stream errors are reported through CPAL's separate error callback (logged outside the data path).

Each channel is routed to its selected physical output device (or the default). Channels sharing an output are mixed in one stream. Output changes trigger a stream rebuild with a one-second retry when a device is unavailable.

## Lite-mode signal paths

### Test tone

A channel test oscillator (Sound 220 Hz, Chat 330 Hz, Game 440 Hz at low amplitude) runs through that channel's volume, mute, and EQ before reaching its physical output. This is the audible per-channel DSP path in the MVP.

### Microphone preview

Microphone capture is opt-in (`preview_mic`, default false). When enabled, the default input device's first channel is copied through a lock-free ring buffer into the Mic channel's output stream, processed by the Mic channel's volume, mute, and EQ. Preview is skipped when the default input is not F32 or its sample rate differs from the Mic channel's output rate.

The MVP does **not** capture arbitrary application/system audio and does not expose `CleanChannel Sound`, `CleanChannel Chat`, `CleanChannel Game`, or a virtual microphone to other applications. Full mode requires a signed thin Windows driver that transports audio to and from this user-mode host; driver installation is not triggered by profiles or game launches.

## Automation

Global shortcuts toggle full mute and full off. Registration conflicts or invalid shortcuts are logged without terminating the host. Shortcut registration and the Win32 message pump run on the automation thread; the manager unregisters on stop.

A 150 ms foreground poll resolves the executable name. A candidate must remain stable for 300 ms before `Core::set_focus` activates the highest-priority enabled matching profile. Matching is case-insensitive with optional `.exe`. Profile scope is the whole logical channel bus; focus leaving a matched process does not yet restore previous settings.

## Local control

HTTP binds only to `127.0.0.1:<api_port>` (default `47831`). MCP uses stdio. Requests validate JSON shapes and numeric ranges in the core. No account or network service is required. Remote listen addresses and credential/token logging are out of scope for the MVP.

## Future boundary

[ADR-0006](adr/0006-rust-native-control-plane.md) supersedes ADR-0001's UI/control-language choice while retaining its driver boundary. Stable channel slots ([ADR-0002](adr/0002-stable-channel-slots.md)) and focused profiles ([ADR-0004](adr/0004-focused-profiles-and-best-effort-app-routing.md)) remain applicable when virtual endpoints exist.
