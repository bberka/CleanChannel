param(
    [ValidateSet("Debug", "Release")]
    [string] $Configuration = "Release"
)

$ErrorActionPreference = "Stop"
$manifest = Join-Path $PSScriptRoot "..\src\native\Cargo.toml"
$buildArgs = @()
if ($Configuration -eq "Release") {
    $buildArgs = @("--release")
}

cargo fmt --manifest-path $manifest --all --check
if ($LASTEXITCODE -ne 0) { throw "Rust formatting check failed." }

$clippyArgs = @("clippy", "--manifest-path", $manifest, "--workspace", "--all-targets") + $buildArgs + @("--", "-D", "warnings")
cargo @clippyArgs
if ($LASTEXITCODE -ne 0) { throw "Rust clippy check failed." }

$testArgs = @("test", "--manifest-path", $manifest, "--workspace") + $buildArgs
cargo @testArgs
if ($LASTEXITCODE -ne 0) { throw "Rust tests failed." }

$buildCommandArgs = @("build", "--manifest-path", $manifest, "--workspace") + $buildArgs
cargo @buildCommandArgs
if ($LASTEXITCODE -ne 0) { throw "Rust build failed." }

Write-Output "CleanChannel Rust workspace verification passed."
