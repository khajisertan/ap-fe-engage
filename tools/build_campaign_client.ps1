[CmdletBinding()]
param(
    [switch]$ReleaseProfile,
    [switch]$CreditsRowFixture,
    [switch]$EngageLinkPreviewFixture,
    [switch]$ShopRecoveryFixture,
    [switch]$BattleRecoveryFixture,
    [switch]$AdmissionFixture,
    [switch]$CompletionLootFixture,
    [switch]$Offline,
    [string]$CandidateDirectory='artifacts/release'
)
$ErrorActionPreference = 'Stop'
$profileFile = Join-Path $PSScriptRoot 'campaign_build_profiles.json'
$profiles = Get-Content -Raw -LiteralPath $profileFile | ConvertFrom-Json
if ($profiles.schema -ne 1) { throw 'Unsupported campaign build profile schema.' }
$selected = @($profiles.profiles.PSObject.Properties | Where-Object {
    $_.Name -ne 'release-profile' -and $PSBoundParameters[$_.Value.switch]
})
if ($selected.Count -gt 1) { throw 'Select only one diagnostic fixture.' }
$selectedProfile = if ($selected.Count) { $selected[0].Value } else { $profiles.profiles.'release-profile' }
if (!$selectedProfile) { throw 'Missing release-profile build definition.' }

$taskWorkspace = Split-Path $PSScriptRoot -Parent
$env:RUSTUP_HOME = Join-Path $taskWorkspace '.tools/rustup'
$env:CARGO_HOME = Join-Path $taskWorkspace '.tools/cargo'
$compilerRoot = Join-Path $taskWorkspace '.tools/arm-gnu-13.3/arm-gnu-toolchain-13.3.rel1-mingw-w64-i686-aarch64-none-elf'
$env:CC_aarch64_skyline_switch = Join-Path $compilerRoot 'bin/aarch64-none-elf-gcc.exe'
$env:AR_aarch64_skyline_switch = Join-Path $compilerRoot 'bin/aarch64-none-elf-ar.exe'
$versionMatch = Get-Content (Join-Path $taskWorkspace "engage-client/Cargo.toml") | Select-String '^version = "([^"]+)"' | Select-Object -First 1
$clientVersion = $versionMatch.Matches[0].Groups[1].Value
$candidateRoot = if ([System.IO.Path]::IsPathRooted($CandidateDirectory)) {
    $CandidateDirectory
} else {
    Join-Path $taskWorkspace $CandidateDirectory
}
New-Item -ItemType Directory -Force -Path $candidateRoot | Out-Null
$awsPatch = (Join-Path $taskWorkspace '.tools/aws-lc-sys-switch').Replace('\','/')
$libcPatch = (Join-Path $taskWorkspace 'ap-runtime/vendor/libc-nnsdk').Replace('\','/')
$patchFile = Join-Path $candidateRoot 'cargo-patch.toml'
$patchConfig = 'patch.crates-io.aws-lc-sys.path="' + $awsPatch + '"' + "`n" + 'patch.crates-io.libc-nnsdk.path="' + $libcPatch + '"'
[IO.File]::WriteAllText($patchFile,$patchConfig,(New-Object Text.UTF8Encoding($false)))
Push-Location $taskWorkspace
try {
    $clientFeatures = $selectedProfile.features -join ','
    $variant = $selectedProfile.variant
    $ordinaryRelease = $clientFeatures -eq 'release-profile'
    if ($ordinaryRelease) {
        $releaseInputs = & python -B tools/release_build_provenance.py capture
        if ($LASTEXITCODE -ne 0) { throw 'Could not record release build inputs.' }
    }
    $buildArgs = @('skyline','build','--release','--','--manifest-path','engage-client/Cargo.toml','--lib','--features',$clientFeatures,'--config',$patchFile)
    $buildArgs += '--locked'
    if ($Offline) { $buildArgs += '--offline' }
    & (Join-Path $taskWorkspace '.tools/skyline/bin/cargo-skyline.exe') @buildArgs
    if ($LASTEXITCODE -ne 0) { throw 'Campaign client build failed.' }
    & python -B tools/audit_hook_symbols.py 'engage-client/target/aarch64-skyline-switch/release/libengage_ap.so' --output (Join-Path $candidateRoot 'hook-symbol-audit.json')
    if ($LASTEXITCODE -ne 0) { throw 'Hook exports collide with native SDK symbols; refusing candidate publication.' }
    foreach ($extension in @('nro','so')) {
        Copy-Item -LiteralPath (Join-Path $taskWorkspace "engage-client/target/aarch64-skyline-switch/release/libengage_ap.$extension") -Destination (Join-Path $candidateRoot "engage-ap-campaign-$clientVersion$variant.$extension")
    }
    $candidateLock = Join-Path $candidateRoot "Cargo.campaign-$clientVersion$variant.lock"
    Copy-Item -LiteralPath (Join-Path $taskWorkspace 'engage-client/Cargo.lock') -Destination $candidateLock
    if ($ordinaryRelease) {
        $candidateBinary = Join-Path $candidateRoot "engage-ap-campaign-$clientVersion$variant.nro"
        & python -B tools/release_build_provenance.py record $releaseInputs $candidateBinary $candidateLock
        if ($LASTEXITCODE -ne 0) { throw 'Could not record release build provenance.' }
    }
} finally { Pop-Location }
