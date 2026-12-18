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
$desktop = [Environment]::GetFolderPath([Environment+SpecialFolder]::DesktopDirectory, [Environment+SpecialFolderOption]::Create)
$programs = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs, [Environment+SpecialFolderOption]::Create)
$desktopShortcut = Join-Path $desktop 'HMI Migration Tool.lnk'
$menuShortcut = Join-Path $programs 'HMI Migration Tool\HMI Migration Tool.lnk'
if ((Test-Path -LiteralPath $desktopShortcut) -or (Test-Path -LiteralPath $menuShortcut)) {
    throw 'O ambiente já contém atalhos do aplicativo. Use um runner/VM limpo para não alterar atalhos anteriores.'
}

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
    Verify-Shortcuts
}
function Verify-Shortcuts {
    $shell = New-Object -ComObject WScript.Shell
    foreach ($path in @($desktopShortcut, $menuShortcut)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Atalho ausente: $path" }
        $link = $shell.CreateShortcut($path)
        $expected = Join-Path $installed 'HMI_Migration_Tool.exe'
        if ([IO.Path]::GetFullPath($link.TargetPath) -ine [IO.Path]::GetFullPath($expected)) { throw "Destino incorreto no atalho: $path" }
        if ($link.WorkingDirectory.TrimEnd('\') -ine $installed.TrimEnd('\')) { throw "Pasta de trabalho incorreta no atalho: $path" }
    }
}
try {
foreach ($route in @('msi','setup')) {
    Write-Host "Testando instalação pela rota: $route"
    try {
        if ($route -eq 'msi') {
            Run-Hidden 'msiexec.exe' ('/i "' + $msi + '" /qn /norestart INSTALLFOLDER="' + $installed + '" /L*v "' + (Join-Path $testRoot 'msi-install.log') + '"')
        } else {
            # NSIS requires /D last; it consumes the remaining path including spaces.
            Run-Hidden $setup ('/S /D=' + $installed)
        }
        Verify-Installed $route
        Remove-Item -LiteralPath $desktopShortcut -Force
        # Setup extracts its MSI into a temporary plugin directory. Repair from
        # the supplied, verified MSI must recache that source before forcing
        # payload/shortcut restoration; /fas alone reuses the expired source.
        Run-Hidden 'msiexec.exe' ('/fvas "' + $msi + '" /qn /norestart /L*v "' + (Join-Path $testRoot ($route + '-repair.log')) + '"')
        Verify-Shortcuts
        $remembered = Get-ItemPropertyValue -LiteralPath 'HKCU:\Software\celloweb-ai\HMI Migration Tool' -Name InstallFolder
        if ($remembered.TrimEnd('\') -ne $installed.TrimEnd('\')) { throw 'Diretório de instalação não foi persistido.' }
    }
    finally {
        Run-Hidden 'msiexec.exe' ('/x "' + $msi + '" /qn /norestart /L*v "' + (Join-Path $testRoot ($route + '-uninstall.log')) + '"')
    }
    foreach ($line in Get-Content -LiteralPath (Join-Path $package 'SHA256SUMS.txt')) {
        $digest, $relative = $line -split '  ', 2
        if (Test-Path -LiteralPath (Join-Path $installed $relative)) { throw "Desinstalação manteve arquivo do pacote: $relative" }
    }
    if ((Test-Path -LiteralPath $desktopShortcut) -or (Test-Path -LiteralPath $menuShortcut)) { throw 'Desinstalação manteve atalho do aplicativo.' }
    Write-Host "Payload, autoteste e desinstalação aprovados: $route"
    $results += @{route=$route;installed_payload_verified=$true;self_test_passed=$true;desktop_shortcut_verified=$true;start_menu_shortcut_verified=$true;shortcut_repair_verified=$true;shortcuts_removed_on_uninstall=$true;uninstall_passed=$true}
}
}
catch {
    foreach ($log in Get-ChildItem -LiteralPath $testRoot -File -Filter '*.log') {
        Write-Host "Diagnóstico: $($log.Name)"
        foreach ($match in Select-String -LiteralPath $log.FullName -Pattern 'Return value 3', 'Error [0-9]{4}[.:]', 'Note: 1: (1308|1311|1316|1706|2203)' -Context 12,4) {
            $match.Context.PreContext | Write-Host
            $match.Line | Write-Host
            $match.Context.PostContext | Write-Host
        }
        Get-Content -LiteralPath $log.FullName -Tail 100 | Write-Host
    }
    throw
}
$results | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $release ($stem + '_InstallationTests.json')) -Encoding utf8
