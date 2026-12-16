# ADR-0006: Use Rust and GPUI for the application

## Status

Accepted

## Date

2026-12-21

## Context

The initial Avalonia checkpoint established the channel, profile, and recovery vocabulary but did not implement audio routing. Maintaining separate .NET UI/control and Rust audio runtimes added IPC and duplicated domain models before a working audio path existed. The product now prioritizes a small native runtime and equivalent CLI, API, agent, and desktop control.

## Decision

Implement the desktop, control plane, audio host, automation, CLI, HTTP API, and MCP server as Rust crates in one Cargo workspace. GPUI provides the Windows desktop. CPAL provides the physical WASAPI path for the MVP. A shared core crate owns persistent settings and validated transitions, so all control surfaces observe the same channel and profile state.

The HTTP server binds only to loopback. MCP uses stdio. No audio callback performs configuration I/O, logging, network calls, or account checks.

The virtual endpoint layer remains a separate future Windows driver project. It is not replaced by user-mode Rust and is not part of the MVP.

## Alternatives considered

- **Retain Avalonia and a separate Rust host:** rejected for the MVP because it preserves two runtimes and a versioned IPC boundary without delivering a proven audio path.
- **Electron or webview UI:** rejected because the requested native GPUI shell avoids an additional browser/JavaScript runtime.
- **Driverless equals full Sonar routing:** rejected. Physical-device processing is useful but does not expose virtual application endpoints.

## Consequences

- The managed application, managed tests, and old AudioHost placeholder are removed rather than left as competing implementations.
- Control surfaces share state without a UI-to-host protocol in the initial process.
- GPUI and native dependency builds require Rust and Windows platform tooling.
- Multi-process live state synchronization can be added later behind the core control boundary if needed.
- Full virtual-channel routing remains blocked on a signed virtual endpoint implementation.
