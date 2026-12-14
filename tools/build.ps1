param([switch]$ReleaseOnly)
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
python (Join-Path $PSScriptRoot 'fetch_assets.py') --verify-optional --offline
if ($LASTEXITCODE) { exit $LASTEXITCODE }
if (-not $ReleaseOnly) {
    cargo fmt --all -- --check
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo clippy --workspace --all-targets --locked -- -D warnings
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    cargo test --workspace --locked
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
cargo build --release --locked
exit $LASTEXITCODE
