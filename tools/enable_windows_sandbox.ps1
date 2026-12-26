param([Parameter(Mandatory=$true)][string]$ResultFile)
# Run elevated. Never restart the host or change its boot/security policy.
$ErrorActionPreference = 'Stop'
$result = [ordered]@{passed=$false; feature='Containers-DisposableClientVM'; restart_required=$false; started_utc=[DateTime]::UtcNow.ToString('o')}
try {
    $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        throw 'O Windows exige uma sessao de administrador para habilitar o Windows Sandbox.'
    }
    $before = Get-WindowsOptionalFeature -Online -FeatureName $result.feature
    $result.before = [string]$before.State
    if ($before.State -eq 'Enabled') {
        $result.passed = $true
    } else {
        $change = Enable-WindowsOptionalFeature -Online -FeatureName $result.feature -All -NoRestart
        $result.restart_required = [bool]$change.RestartNeeded
        $result.after = [string](Get-WindowsOptionalFeature -Online -FeatureName $result.feature).State
        $result.passed = $result.after -in @('Enabled','EnablePending')
    }
} catch {
    $result.error = $_.Exception.Message
} finally {
    $result.finished_utc = [DateTime]::UtcNow.ToString('o')
    $result | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $ResultFile -Encoding utf8
}
if (-not $result.passed) { exit 1 }
if ($result.restart_required) { exit 3010 }
