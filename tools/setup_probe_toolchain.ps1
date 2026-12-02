$ErrorActionPreference = 'Stop'
$workspace = Split-Path $PSScriptRoot -Parent
$env:GIT_TERMINAL_PROMPT = '0'
$env:GCM_INTERACTIVE = 'Never'
$sourceCommit = 'fabcf8e5bebc0d31e33717778a89df97d2b0e443'
$helperRoot = Join-Path $workspace '.tools/skyline'
$sourceRoot = Join-Path $workspace '.tools/rust-src'
function Check-Exit([string] $action) {
    if ($LASTEXITCODE -ne 0) { throw "$action failed with exit code $LASTEXITCODE" }
}
if (!(Test-Path -LiteralPath "$helperRoot/bin/cargo-skyline.exe")) {
    # Install the host helper before selecting the isolated rustup home.
    cargo +stable install cargo-skyline --version 3.5.0 --locked --root $helperRoot
    Check-Exit 'Skyline helper installation'
}
if (!(Test-Path -LiteralPath "$sourceRoot/.git")) {
    git clone --depth 1 --branch skyline https://github.com/skyline-rs/rust-src.git $sourceRoot
    Check-Exit 'Custom Rust source download'
    git -C $sourceRoot fetch --depth 1 origin $sourceCommit
    Check-Exit 'Pinned source fetch'
    git -C $sourceRoot checkout --detach $sourceCommit
    Check-Exit 'Pinned source checkout'
}
$actualCommit = git -C $sourceRoot rev-parse HEAD
Check-Exit 'Source revision check'
if ($actualCommit -ne $sourceCommit) { throw "Custom source revision differs: $actualCommit" }
git -C $sourceRoot submodule update --init --depth 1 library/backtrace
Check-Exit 'Backtrace source download'
$env:RUSTUP_HOME = Join-Path $workspace '.tools/rustup'
rustup toolchain install nightly-2026-02-14 --profile minimal --no-self-update
Check-Exit 'Workspace compiler installation'
$compiler = Join-Path $env:RUSTUP_HOME 'toolchains/nightly-2026-02-14-x86_64-pc-windows-msvc'
$stdlibSource = Join-Path $compiler 'lib/rustlib/src/rust'
if (!(Test-Path -LiteralPath $stdlibSource)) {
    New-Item -ItemType Directory -Path (Split-Path $stdlibSource -Parent) -Force | Out-Null
    New-Item -ItemType Junction -Path $stdlibSource -Target $sourceRoot | Out-Null
} elseif ((Get-Item -LiteralPath $stdlibSource).Target -ne $sourceRoot) {
    throw "Existing compiler source link differs: $stdlibSource"
}
rustup toolchain link skyline-v3 $compiler
Check-Exit 'Workspace Skyline alias setup'
Write-Host 'Workspace Skyline toolchain ready. After preparing the campaign build inputs, run tools/build_campaign_client.ps1 -ReleaseProfile.'

