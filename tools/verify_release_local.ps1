# Run with pwsh on an isolated Windows x64 release machine with Rust 1.99.1.
[CmdletBinding()]
param(
    [switch]$Baseline,
    [switch]$OfflineAssets,
    [string]$Python = 'python',
    [string]$TrainingPython = $Python
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::Is64BitOperatingSystem) { throw 'Run under PowerShell 7 on Windows x64.' }
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
$folder = Join-Path $PWD ("evidence/local-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $folder | Out-Null
$env:HMI_MIGRATION_FORCE_CPU = '1'
$env:HMI_MIGRATION_CACHE_DIR = Join-Path $folder 'cache'
$env:RUSTUP_TOOLCHAIN = '1.99.1'
$env:CARGO_INCREMENTAL = '0'
$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
$package = "release/HMI_Migration_Tool_${version}_Windows_x64"
$manifest = [ordered]@{
    version=$version; baseline=[bool]$Baseline; passed=$false
    lock=(Get-FileHash Cargo.lock).Hash; assets=(Get-FileHash runtime/asset-manifest.json).Hash
    checks=@(); pending=@('DirectML', 'PI Vision', 'Private corpus'); artifacts=@()
}
function Invoke-Check([string]$Name, [string[]]$Command) {
    $log = Join-Path $folder "$Name.log"
    $test = [ordered]@{name=$Name; command=$Command; result='running'; exitCode=$null; skipped=@()}
    $manifest.checks += $test
    $program = $Command[0]
    $arguments = @($Command | Select-Object -Skip 1)
    # Successful quiet tools (notably cargo fmt --check) emit no pipeline
    # objects, so Tee-Object alone does not create their evidence file.
    [IO.File]::WriteAllText($log, '')
    & $program @arguments 2>&1 | Tee-Object -FilePath $log
    $test.exitCode = $LASTEXITCODE
    $test.skipped = @(Select-String -Path $log -Pattern 'skipped=\d+|[1-9]\d* ignored|\.\.\. ignored|\.\.\. skipped' | ForEach-Object Line)
    if ($test.exitCode -ne 0) { $test.result = 'failed'; throw "Failed $Name ($($test.exitCode))" }
    $test.result = if ($test.skipped.Count) { 'passed-with-skips' } else { 'passed' }
}
try {
    if (!$env:RUNNER_TEMP) { $env:RUNNER_TEMP = $folder }
    Invoke-Check revision @('git','rev-parse','HEAD')
    Invoke-Check status @('git','status','--porcelain')
    Invoke-Check rust @('rustc','-vV')
    if (!(Select-String -Path "$folder/rust.log" -Pattern '^rustc 1\.99\.1 ')) { throw 'Rust 1.99.1 required' }
    Invoke-Check python @($Python,'--version')
    Invoke-Check cargo @('cargo','--version')
    if (!$OfflineAssets) { Invoke-Check provision @($Python,'tools/fetch_assets.py') }
    Invoke-Check assets @($Python,'tools/fetch_assets.py','--offline')
    Invoke-Check neutrality @($Python,'tools/check_neutrality.py','--repo')
    Invoke-Check tools @($Python,'-m','unittest','discover','-v','-s','tools','-p','test_*.py')
    # Research dependencies live outside the application's runtime environment.
    Invoke-Check training @($TrainingPython,'-m','unittest','discover','-v','-s','tools/model_training/tests')
    Invoke-Check fmt @('cargo','fmt','--all','--','--check')
    Invoke-Check clippy @('cargo','clippy','--workspace','--all-targets','--locked','--','-D','warnings')
    Invoke-Check tests @('cargo','test','--workspace','--locked')
    Invoke-Check preparation @($Python,'tools/accept_preparation.py')
    if ($Baseline) { $manifest.pending += @('audit','deny','package','installers') }
    else {
        Invoke-Check auditTool @('cargo','install','cargo-audit','--version','0.23.0','--locked')
        Invoke-Check denyTool @('cargo','install','cargo-deny','--version','0.22.2','--locked')
        Invoke-Check audit @($Python,'tools/check_dependency_health.py',(Join-Path $folder 'dependency-health.json'))
        Invoke-Check deny @('cargo','deny','--locked','check')
        Invoke-Check package @($Python,'tools/package.py')
        Invoke-Check portableProof @($Python,'tools/package.py','--check-portable',$package)
        Invoke-Check portable @($Python,'tools/check_neutrality.py','--package-dir',$package)
        Invoke-Check compilers @($Python,'tools/provision_installers.py')
        Invoke-Check installers @($Python,'tools/installers.py')
        Invoke-Check installation @('pwsh','-NoProfile','-File','tools/test_installers.ps1','-PackageDirectory',$package)
        $manifest.artifacts = @(Get-ChildItem release -File -Filter "*_${version}_*" | Get-FileHash | Select-Object Path,Hash)
    }
    $manifest.passed = $true
} finally {
    $manifest | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $folder 'manifest.json') -Encoding utf8
    Write-Host $folder
}
