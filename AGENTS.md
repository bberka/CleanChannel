# CleanChannel Agent Instructions

## Project context

CleanChannel is a Windows-first, Rust-native audio control application. GPUI provides the desktop shell; the audio engine, control plane, command-line interface, local HTTP API, MCP server, and automation all share the same Rust state. The MVP uses physical WASAPI endpoints. Virtual endpoints and kernel drivers are future work and must not be described as implemented.

## Technology

- Rust stable (`rust-version = 1.88`), Cargo workspace in `src/native`.
- GPUI `0.3` for the desktop UI.
- CPAL `0.18` for Windows WASAPI audio streams.
- Axum for a loopback-only HTTP API; `rmcp` for MCP over stdio.
- `global-hotkey` and Win32 foreground-process detection for automation.
- Serde + TOML for persistent, account-independent local configuration.

## Commands

Run repository verification from the root:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File eng\verify.ps1 -Configuration Release
```

For focused work:

```powershell
cargo test --manifest-path src\native\Cargo.toml -p cleanchannel-core
cargo test --manifest-path src\native\Cargo.toml -p cleanchannel-audio
cargo check --manifest-path src\native\Cargo.toml -p cleanchannel-gpui
cargo run --manifest-path src\native\Cargo.toml -p cleanchannel-control -- status
```

## Engineering conventions

- Read `CONTEXT.md`, the applicable ADRs, target source and tests before changing behavior. Use established domain terms.
- Share control state through the core crate; do not create divergent UI/API/CLI state stores.
- Audio callbacks must not allocate, log, block, access the network, or check accounts/licenses. Keep UI and control operations off the real-time thread.
- Keep the HTTP listener on `127.0.0.1`; MCP uses stdio. Validate IDs and numeric settings at every boundary.
- Never log audio samples, credentials, entitlement tokens, or license keys.
- Add focused tests with behavior changes and run full verification before committing.
- Keep changes focused. Preserve user changes and never discard unrelated work.

## Boundaries

- No Pro implementation, AI models, premium content, signing keys, account/billing secrets, or production licensing claims in this repository.
- Basic audio and local controls must not require a network service.
- Do not claim virtual endpoints, system-wide application routing, microphone processing, driver signing, or production-ready audio unless those paths are implemented and verified.
- Lite mode cannot route arbitrary applications into separate virtual channels. Document this limitation explicitly.
- A future virtual endpoint driver belongs outside the real-time DSP and control plane.

## Context loading

Read `CONTEXT.md`, relevant files in `docs/adr/`, `docs/architecture.md`, and `docs/roadmap.md` as needed. `README.md` documents current verified capabilities, not aspirations.

## Repository workflows

Issues and specs live under `.scratch/<feature-slug>/` (see `docs/agents/issue-tracker.md`). Canonical triage labels are `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, and `wontfix`.
