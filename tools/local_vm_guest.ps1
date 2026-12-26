# Invoked only by the disposable Windows Sandbox logon command. No Python,
# network, GitHub credentials, repository or user documents are mapped in.
$ErrorActionPreference = 'Stop'
$inputRoot = 'C:\HmiInput'
$results = 'C:\HmiResults'
$manifest = Get-Content -LiteralPath (Join-Path $inputRoot 'vm-manifest.json') -Raw | ConvertFrom-Json
$receipt = [ordered]@{schema=1;passed=$false;run_id=$manifest.run_id;version=$manifest.version;started_utc=[DateTime]::UtcNow.ToString('o')}
$isolated = $false
function Text-Hash([string]$Value) {
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try { return ([BitConverter]::ToString($algorithm.ComputeHash([Text.Encoding]::UTF8.GetBytes($Value)))).Replace('-','').ToLowerInvariant() }
    finally { $algorithm.Dispose() }
}
function Heartbeat([string]$Phase) {
    @{phase=$Phase;run_id=$manifest.run_id;utc=[DateTime]::UtcNow.ToString('o')} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $results 'heartbeat.json') -Encoding utf8
}
try {
    $machine = Get-CimInstance Win32_ComputerSystem
    $identity = Get-ItemPropertyValue -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Cryptography' -Name MachineGuid
    $receipt.guest_id_hash = Text-Hash $identity
    $receipt.host_id_hash = $manifest.host_id_hash
    if ($machine.Model -notmatch 'Virtual Machine' -or $receipt.guest_id_hash -eq $manifest.host_id_hash -or $env:COMPUTERNAME -eq $manifest.host_computer_name) {
        throw 'Execucao recusada: o convidado nao e uma VM distinta do host.'
    }
    if ($manifest.schema -ne 1 -or $manifest.run_id -notmatch '^[a-f0-9]{32}$' -or $manifest.version -notmatch '^\d+\.\d+\.\d+$') { throw 'Manifesto de execucao invalido.' }
    $isolated = $true
    $receipt.machine = @{manufacturer=$machine.Manufacturer;model=$machine.Model;windows_build=[Environment]::OSVersion.Version.Build}
    $receipt.boot_time_utc = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToUniversalTime().ToString('o')
    Start-Transcript -LiteralPath (Join-Path $results 'guest-transcript.log') | Out-Null
    Heartbeat 'verify-inputs'
    $scratch = Join-Path 'C:\HmiLocal' $manifest.run_id
    if (Test-Path -LiteralPath $scratch) { throw 'A VM foi reutilizada; a pasta desta execucao ja existe.' }
    $packages = Join-Path $scratch 'packages'
    $env:RUNNER_TEMP = Join-Path $scratch 'temp'
    New-Item -ItemType Directory -Path $packages,$env:RUNNER_TEMP | Out-Null
    $receipt.artifacts = @()
    foreach ($artifact in $manifest.artifacts) {
        if ([IO.Path]::GetFileName($artifact.name) -cne $artifact.name) { throw 'Nome de artefato invalido.' }
        $source = Join-Path $inputRoot $artifact.name
        if ((Get-Item -LiteralPath $source).Length -ne $artifact.bytes -or (Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash.ToLowerInvariant() -ne $artifact.sha256) { throw "Artefato divergente: $($artifact.name)" }
        Copy-Item -LiteralPath $source -Destination $packages
        if ((Get-FileHash -LiteralPath (Join-Path $packages $artifact.name) -Algorithm SHA256).Hash.ToLowerInvariant() -ne $artifact.sha256) { throw 'A copia do artefato foi alterada.' }
        $receipt.artifacts += @{name=$artifact.name;bytes=$artifact.bytes;sha256=$artifact.sha256}
    }
    foreach ($tool in $manifest.tools) {
        if ([IO.Path]::GetFileName($tool.name) -cne $tool.name) { throw 'Nome de ferramenta invalido.' }
        if ((Get-FileHash -LiteralPath (Join-Path $inputRoot $tool.name) -Algorithm SHA256).Hash.ToLowerInvariant() -ne $tool.sha256) { throw 'Ferramenta de teste alterada.' }
    }
    $receipt.tools = $manifest.tools
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $stem = "HMI_Migration_Tool_$($manifest.version)_Windows_x64"
    $zip = [IO.Compression.ZipFile]::OpenRead((Join-Path $packages ($stem + '_Portatil.zip')))
    try {
        $names = New-Object 'Collections.Generic.HashSet[string]' ([StringComparer]::OrdinalIgnoreCase)
        $total = 0L
        foreach ($entry in $zip.Entries) {
            if (-not $entry.FullName.StartsWith($stem + '/', [StringComparison]::Ordinal) -or $entry.FullName.Contains('\')) { throw 'Caminho ZIP invalido.' }
            $destination = [IO.Path]::GetFullPath((Join-Path $packages $entry.FullName))
            if (-not $destination.StartsWith($packages + '\',[StringComparison]::OrdinalIgnoreCase) -or -not $names.Add($destination)) { throw 'Entrada ZIP duplicada ou fora do pacote.' }
            $total += $entry.Length
            if ($total -gt 1073741824 -or $names.Count -gt 10000) { throw 'Limite de extracao ZIP excedido.' }
        }
    } finally { $zip.Dispose() }
    [IO.Compression.ZipFile]::ExtractToDirectory((Join-Path $packages ($stem + '_Portatil.zip')),$packages)
    Heartbeat 'installation-repair-uninstallation'
    & (Join-Path $inputRoot 'test_installers.ps1') -PackageDirectory (Join-Path $packages $stem) -ReportDirectory $results
    $lifecycleFile = Join-Path $results ($stem + '_InstallationTests.json')
    $lifecycle = Get-Content -LiteralPath $lifecycleFile -Raw | ConvertFrom-Json
    if ($lifecycle.passed -ne $true -or $lifecycle.routes.Count -ne 2) { throw 'As duas rotas de instalacao nao foram aprovadas.' }
    $receipt.lifecycle = $lifecycle
    $receipt.passed = $true
} catch {
    $receipt.error = $_.Exception.Message
    $receipt.error_details = ($_ | Out-String)
} finally {
    if ($isolated) {
        # Retain genuine MSI logs and each installed/repaired application self-test.
        $lifecycleFile = Join-Path $results ("HMI_Migration_Tool_$($manifest.version)_Windows_x64_InstallationTests.json")
        if (Test-Path -LiteralPath $lifecycleFile) {
            $lifecycle = Get-Content -LiteralPath $lifecycleFile -Raw | ConvertFrom-Json
            $receipt.lifecycle = $lifecycle
            $testPath = [IO.Path]::GetFullPath($lifecycle.test_root)
            if ($testPath.StartsWith($env:RUNNER_TEMP + '\',[StringComparison]::OrdinalIgnoreCase)) {
                $evidence = Join-Path $results 'evidence'
                New-Item -ItemType Directory -Path $evidence -Force | Out-Null
                Get-ChildItem -LiteralPath $testPath -File -Filter '*.log' | Copy-Item -Destination $evidence
                Get-ChildItem -LiteralPath $testPath -Directory -Filter '*-self-test' | Copy-Item -Destination $evidence -Recurse
            }
        }
        Heartbeat 'complete'
        Stop-Transcript -ErrorAction SilentlyContinue | Out-Null
    }
    $receipt.finished_utc = [DateTime]::UtcNow.ToString('o')
    $receipt.files = @(Get-ChildItem -LiteralPath $results -Recurse -File | Where-Object Name -notin @('complete.json','complete.partial','heartbeat.json') | ForEach-Object {
        @{name=$_.FullName.Substring($results.Length+1).Replace('\','/');bytes=$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}
    })
    $receipt | ConvertTo-Json -Depth 16 | Set-Content -LiteralPath (Join-Path $results 'complete.partial') -Encoding utf8
    Move-Item -LiteralPath (Join-Path $results 'complete.partial') -Destination (Join-Path $results 'complete.json')
    # This command is reachable only in a verified guest; the host is never rebooted.
    if ($isolated) { & shutdown.exe /s /t 3 | Out-Null }
}
