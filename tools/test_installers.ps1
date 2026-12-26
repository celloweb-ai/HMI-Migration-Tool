param(
    [Parameter(Mandatory=$true)][string]$PackageDirectory,
    [string]$ReportDirectory,
    [ValidateRange(60,1200)][int]$ProcessTimeoutSeconds=600
)
$ErrorActionPreference = 'Stop'
if (-not $env:RUNNER_TEMP) { throw 'Execute em uma VM Windows descartavel com RUNNER_TEMP definido.' }
$machine = Get-CimInstance Win32_ComputerSystem
if ($machine.Model -notmatch 'Virtual Machine|VirtualBox|VMware|KVM|QEMU|HVM domU') {
    throw 'Teste recusado: o computador nao foi identificado como uma VM. Nao execute no host.'
}
$package = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
$release = Split-Path -Parent $package
$stem = Split-Path -Leaf $package
$msi = Join-Path $release ($stem + '.msi')
$setup = Join-Path $release ($stem + '_Setup.exe')
$portableProof = Get-Content -LiteralPath (Join-Path $package 'self-test.json') -Raw | ConvertFrom-Json
$version = $portableProof.version
if ($portableProof.passed -ne $true -or $portableProof.app -ne 'HMI Migration Tool' -or $stem -ne "HMI_Migration_Tool_$($version)_Windows_x64") {
    throw 'O pacote portatil nao corresponde a versao aprovada.'
}
$hashes = @{}
foreach ($line in Get-Content -LiteralPath (Join-Path $package 'SHA256SUMS.txt')) {
    $digest, $relative = $line -split '  ',2
    if ($digest -notmatch '^[a-f0-9]{64}$' -or -not $relative -or $hashes.ContainsKey($relative)) { throw 'Manifesto de payload invalido.' }
    $path = [IO.Path]::GetFullPath((Join-Path $package $relative))
    if (-not $path.StartsWith($package.TrimEnd('\') + '\',[StringComparison]::OrdinalIgnoreCase)) { throw 'Arquivo fora do pacote.' }
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $digest) { throw "Pacote divergente: $relative" }
    $hashes[$relative] = $digest
}
$hashes['SHA256SUMS.txt'] = (Get-FileHash -LiteralPath (Join-Path $package 'SHA256SUMS.txt') -Algorithm SHA256).Hash.ToLowerInvariant()
if (@(Get-ChildItem -LiteralPath $package -Recurse -File).Count -ne $hashes.Count) { throw 'O manifesto nao cobre todos os arquivos do pacote.' }
# Never query Win32_Product: enumeration can repair unrelated installed products.
$appKey = 'HKCU:\Software\celloweb-ai\HMI Migration Tool'
if (Test-Path -LiteralPath $appKey) { throw 'A VM ja contem registro do aplicativo. Use uma VM limpa.' }
foreach ($registry in @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall','HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall','HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall')) {
    foreach ($key in Get-ChildItem -LiteralPath $registry -ErrorAction SilentlyContinue) {
        $product = Get-ItemProperty -LiteralPath $key.PSPath
        if ($product.DisplayName -like 'HMI Migration Tool*') { throw 'A VM ja possui uma instalacao do aplicativo.' }
    }
}
$desktop = [Environment]::GetFolderPath([Environment+SpecialFolder]::DesktopDirectory,[Environment+SpecialFolderOption]::Create)
$programs = [Environment]::GetFolderPath([Environment+SpecialFolder]::Programs,[Environment+SpecialFolderOption]::Create)
$desktopShortcut = Join-Path $desktop 'HMI Migration Tool.lnk'
$menuShortcut = Join-Path $programs 'HMI Migration Tool\HMI Migration Tool.lnk'
if ((Test-Path -LiteralPath $desktopShortcut) -or (Test-Path -LiteralPath $menuShortcut)) { throw 'Atalhos preexistentes: use uma VM limpa.' }
$testRoot = Join-Path (Resolve-Path -LiteralPath $env:RUNNER_TEMP).ProviderPath ('hmi-install-' + [guid]::NewGuid().ToString('N'))
$installed = Join-Path $testRoot 'App With Spaces'
New-Item -ItemType Directory -Path $testRoot | Out-Null
if (-not $ReportDirectory) { $ReportDirectory = $release }
New-Item -ItemType Directory -Path $ReportDirectory -Force | Out-Null
$reportFile = Join-Path $ReportDirectory ($stem + '_InstallationTests.json')
if (Test-Path -LiteralPath $reportFile) { throw 'O relatorio ja existe. Escolha uma nova pasta de evidencia.' }
$report = [ordered]@{
    schema=1; passed=$false; version=$version; started_utc=[DateTime]::UtcNow.ToString('o')
    machine=@{manufacturer=$machine.Manufacturer;model=$machine.Model;windows_build=[Environment]::OSVersion.Version.Build}
    payload_files=$hashes.Count; test_root=$testRoot
    msi_sha256=(Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()
    setup_sha256=(Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    routes=@(); processes=@()
}
$env:HMI_MIGRATION_FORCE_CPU = '1'
$env:HMI_MIGRATION_CACHE_DIR = Join-Path $testRoot 'ocr-cache'
function Save-Report { $report | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath $reportFile -Encoding utf8 }
function Run-Hidden([string]$Program,[string]$Arguments,[switch]$Installer) {
    $process = Start-Process -FilePath $Program -ArgumentList $Arguments -PassThru -WindowStyle Hidden
    if (-not $process.WaitForExit($ProcessTimeoutSeconds * 1000)) {
        & taskkill.exe /PID $process.Id /T /F | Out-Null
        throw "Tempo limite excedido: $Program"
    }
    $process.WaitForExit()
    $report.processes += @{program=(Split-Path -Leaf $Program);arguments=$Arguments;exit_code=$process.ExitCode}
    Save-Report
    $allowed = @(0)
    if ($Installer) { $allowed += 3010 }
    if ($process.ExitCode -notin $allowed) { throw "Processo terminou com codigo $($process.ExitCode): $Program" }
}
function Verify-Shortcuts {
    $shell = New-Object -ComObject WScript.Shell
    foreach ($path in @($desktopShortcut,$menuShortcut)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "Atalho ausente: $path" }
        $link = $shell.CreateShortcut($path)
        $expected = Join-Path $installed 'HMI_Migration_Tool.exe'
        if ([IO.Path]::GetFullPath($link.TargetPath) -ine [IO.Path]::GetFullPath($expected)) { throw "Destino incorreto: $path" }
        if ($link.WorkingDirectory.TrimEnd('\') -ine $installed.TrimEnd('\')) { throw "Diretorio incorreto: $path" }
    }
}
function Verify-Installed([string]$Phase) {
    foreach ($relative in $hashes.Keys) {
        $file = Join-Path $installed $relative
        if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "Arquivo instalado ausente: $relative" }
        if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() -ne $hashes[$relative]) { throw "Payload divergente: $relative" }
    }
    $acceptance = Join-Path $testRoot ($Phase + '-self-test')
    Run-Hidden (Join-Path $installed 'HMI_Migration_Tool.exe') ('--self-test "' + $acceptance + '"')
    $proof = Get-Content -LiteralPath (Join-Path $acceptance 'self-test.json') -Raw | ConvertFrom-Json
    if ($proof.passed -ne $true -or $proof.version -ne $version -or $proof.app -ne 'HMI Migration Tool') { throw "Autoteste invalido: $Phase" }
    Verify-Shortcuts
    $remembered = Get-ItemPropertyValue -LiteralPath $appKey -Name InstallFolder
    if ($remembered.TrimEnd('\') -ine $installed.TrimEnd('\')) { throw 'Diretorio de instalacao nao persistido.' }
}
Save-Report
try {
    foreach ($route in @('msi','setup')) {
        $row = [ordered]@{route=$route;passed=$false}
        $report.routes += $row
        Write-Host "Testando instalacao, reparo e desinstalacao: $route"
        try {
            try {
                if ($route -eq 'msi') {
                    Run-Hidden 'msiexec.exe' ('/i "' + $msi + '" /qn /norestart INSTALLFOLDER="' + $installed + '" /L*v "' + (Join-Path $testRoot 'msi-install.log') + '"') -Installer
                } else {
                    # NSIS /D consumes the remaining command, including spaces.
                    Run-Hidden $setup ('/S /D=' + $installed) -Installer
                    $setupLog = Join-Path $env:TEMP ("HMI_Migration_Tool_$($version)_install.log")
                    if (Test-Path -LiteralPath $setupLog) { Copy-Item -LiteralPath $setupLog -Destination (Join-Path $testRoot 'setup-install.log') }
                }
                Verify-Installed ($route + '-installed')
                $row.installed_payload_verified=$true; $row.self_test_passed=$true
                $row.desktop_shortcut_verified=$true; $row.start_menu_shortcut_verified=$true
                # Damage only this run's installation; repair must restore file and link.
                Remove-Item -LiteralPath $desktopShortcut -Force
                Remove-Item -LiteralPath (Join-Path $installed 'HMI_Migration_Tool.exe') -Force
                if ((Test-Path -LiteralPath $desktopShortcut) -or (Test-Path -LiteralPath (Join-Path $installed 'HMI_Migration_Tool.exe'))) { throw 'A falha de reparo nao foi preparada.' }
                # Recache the verified MSI: Setup's extraction directory has expired.
                Run-Hidden 'msiexec.exe' ('/fvas "' + $msi + '" /qn /norestart /L*v "' + (Join-Path $testRoot ($route + '-repair.log')) + '"') -Installer
                Verify-Installed ($route + '-repaired')
                $row.shortcut_repair_verified=$true; $row.payload_repair_verified=$true; $row.repair_self_test_passed=$true
            } finally {
                Run-Hidden 'msiexec.exe' ('/x "' + $msi + '" /qn /norestart /L*v "' + (Join-Path $testRoot ($route + '-uninstall.log')) + '"') -Installer
            }
            foreach ($relative in $hashes.Keys) {
                if (Test-Path -LiteralPath (Join-Path $installed $relative)) { throw "Arquivo mantido apos desinstalacao: $relative" }
            }
            if ((Test-Path -LiteralPath $desktopShortcut) -or (Test-Path -LiteralPath $menuShortcut)) { throw 'Desinstalacao manteve atalhos.' }
            $remaining = Get-ItemProperty -LiteralPath $appKey -ErrorAction SilentlyContinue
            if ($remaining.InstallFolder -or $remaining.InstalledVersion) { throw 'Desinstalacao manteve registro de instalacao.' }
            $row.uninstall_passed=$true; $row.shortcuts_removed_on_uninstall=$true; $row.installation_registry_removed=$true; $row.passed=$true
        } catch {
            $row.error=$_.Exception.Message
            throw
        } finally { Save-Report }
    }
    $report.passed=$true
} catch {
    $report.error=$_.Exception.Message
    foreach ($log in Get-ChildItem -LiteralPath $testRoot -File -Filter '*.log') {
        Write-Host "Diagnostico: $($log.Name)"
        Get-Content -LiteralPath $log.FullName -Tail 40 | Write-Host
    }
    throw
} finally {
    $report.finished_utc=[DateTime]::UtcNow.ToString('o')
    Save-Report
}
