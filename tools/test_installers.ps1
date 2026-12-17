param([Parameter(Mandatory=$true)][string]$PackageDirectory)
$ErrorActionPreference = 'Stop'
if (-not $env:RUNNER_TEMP) { throw 'Execute o teste de instalação em runner/VM descartável com RUNNER_TEMP definido.' }
$package = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
$release = Split-Path -Parent $package
$stem = Split-Path -Leaf $package
$msi = Join-Path $release ($stem + '.msi')
$setup = Join-Path $release ($stem + '_Setup.exe')
$testRoot = Join-Path $env:RUNNER_TEMP ('hmi-install-' + [guid]::NewGuid().ToString('N'))
$installed = Join-Path $testRoot 'App With Spaces'
New-Item -ItemType Directory -Path $testRoot | Out-Null
$results = @()

function Run-Hidden([string]$Program, [string]$Arguments) {
    $process = Start-Process -FilePath $Program -ArgumentList $Arguments -PassThru -Wait -WindowStyle Hidden
    if ($process.ExitCode -notin @(0,3010)) { throw "Processo terminou com código $($process.ExitCode): $Program" }
}
function Verify-Installed([string]$Route) {
    foreach ($line in Get-Content -LiteralPath (Join-Path $package 'SHA256SUMS.txt')) {
        $digest, $relative = $line -split '  ', 2
        $file = Join-Path $installed $relative
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Arquivo instalado ausente: $relative" }
        if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() -ne $digest) { throw "Payload instalado divergente: $relative" }
    }
    $acceptance = Join-Path $testRoot ($Route + '-self-test')
    Run-Hidden (Join-Path $installed 'HMI_Migration_Tool.exe') ('--self-test "' + $acceptance + '"')
    $report = Get-Content -LiteralPath (Join-Path $acceptance 'self-test.json') -Raw | ConvertFrom-Json
    if (-not $report.passed) { throw 'Autoteste do aplicativo instalado falhou.' }
}
foreach ($route in @('msi','setup')) {
    try {
        if ($route -eq 'msi') {
            Run-Hidden 'msiexec.exe' ('/i "' + $msi + '" /qn /norestart INSTALLFOLDER="' + $installed + '" /L*v "' + (Join-Path $testRoot 'msi-install.log') + '"')
        } else {
            # NSIS requires /D last; it consumes the remaining path including spaces.
            Run-Hidden $setup ('/S /D=' + $installed)
        }
        Verify-Installed $route
    }
    finally {
        Run-Hidden 'msiexec.exe' ('/x "' + $msi + '" /qn /norestart /L*v "' + (Join-Path $testRoot ($route + '-uninstall.log')) + '"')
    }
    if (Test-Path -LiteralPath (Join-Path $installed 'HMI_Migration_Tool.exe')) { throw 'Desinstalação manteve o executável.' }
    $results += @{route=$route;installed_payload_verified=$true;self_test_passed=$true;uninstall_passed=$true}
}
$results | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $release ($stem + '_InstallationTests.json')) -Encoding utf8
