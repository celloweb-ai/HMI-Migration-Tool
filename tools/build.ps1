param([switch]$ReleaseOnly, [string]$ArtifactReport, [string]$Python = 'python')
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
if (Test-Path -LiteralPath '.dev/cargo-home') {
    $env:CARGO_HOME = (Resolve-Path '.dev/cargo-home').Path
}
$rustHost = (& rustc -vV | Select-String '^host: ').ToString().Substring(6)
if ($rustHost -like '*windows-gnu') {
    if (-not (Test-Path -LiteralPath '.dev/zig-cc.cmd')) {
        throw 'Run python tools/setup_gnu_compiler.py first, or use the Windows MSVC toolchain.'
    }
    $env:CC = (Resolve-Path '.dev/zig-cc.cmd').Path
    $env:AR = (Resolve-Path '.dev/zig-ar.cmd').Path
    $env:CFLAGS = '-fno-sanitize=undefined'
    $env:ZIG_GLOBAL_CACHE_DIR = Join-Path $PWD '.dev/zig-cache'
    # Keep Rust's MSVCRT startup objects separate from external UCRT MinGW toolchains.
    if ($env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS -notmatch 'link-self-contained') {
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS = "$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS -C link-self-contained=yes".Trim()
    }
}
$env:CARGO_INCREMENTAL = '0'
& $Python (Join-Path $PSScriptRoot 'fetch_assets.py') --offline
if ($LASTEXITCODE) { exit $LASTEXITCODE }
if (-not $ReleaseOnly) {
    cargo fmt --all -- --check
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo clippy --workspace --all-targets --locked -- -D warnings
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo test --workspace --locked
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
if (!$ArtifactReport) {
    cargo build --release --locked
    exit $LASTEXITCODE
}
# Cargo knows the effective target directory and triple, including .cargo/config.toml.
$executables = @(cargo build --bin hmi-migration-tool --release --locked --message-format=json-render-diagnostics |
    ForEach-Object {
        $event = $_ | ConvertFrom-Json
        if ($event.reason -eq 'compiler-artifact' -and $event.target.name -eq 'hmi-migration-tool' -and
            $event.target.kind -contains 'bin' -and !$event.profile.test -and $event.executable) {
            $event.executable
        }
    })
if ($LASTEXITCODE) { exit $LASTEXITCODE }
if ($executables.Count -ne 1) { throw 'Expected one Cargo release executable' }
$binary = Get-Item -LiteralPath $executables[0] -ErrorAction Stop
# The child Windows PowerShell may inherit a PSModulePath from pwsh without
# Microsoft.PowerShell.Utility. Hash through .NET without changing module paths.
$hasher = [System.Security.Cryptography.SHA256]::Create()
try {
    $stream = [System.IO.File]::OpenRead($binary.FullName)
    try {
        $digest = [BitConverter]::ToString($hasher.ComputeHash($stream)).Replace('-', '').ToLowerInvariant()
    } finally { $stream.Dispose() }
} finally { $hasher.Dispose() }
@{path=$binary.FullName; sha256=$digest} |
    ConvertTo-Json | Set-Content -LiteralPath $ArtifactReport -Encoding UTF8
