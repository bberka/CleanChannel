param(
    [ValidateSet("Debug", "Release")]
    [string] $Configuration = "Release"
)

$ErrorActionPreference = "Stop"
$manifest = Join-Path $PSScriptRoot "..\src\native\Cargo.toml"
$profile = if ($Configuration -eq "Release") { @("--release") } else { @() }

cargo fmt --manifest-path $manifest --all --check
if ($LASTEXITCODE -ne 0) { throw "Rust formatting check failed." }
cargo clippy --manifest-path $manifest --workspace --all-targets @profile -- -D warnings
if ($LASTEXITCODE -ne 0) { throw "Rust clippy check failed." }
cargo test --manifest-path $manifest --workspace @profile
if ($LASTEXITCODE -ne 0) { throw "Rust tests failed." }
cargo build --manifest-path $manifest --workspace @profile
if ($LASTEXITCODE -ne 0) { throw "Rust build failed." }

Write-Output "CleanChannel Rust workspace verification passed."
