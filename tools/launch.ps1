$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
$versionLine = Select-String -LiteralPath (Join-Path $projectRoot 'Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $versionLine) { throw 'Versao do aplicativo nao encontrada em Cargo.toml.' }
$appVersion = $versionLine.Matches[0].Groups[1].Value
$appPath = Join-Path $projectRoot "release/HMI_Migration_Tool_${appVersion}_Windows_x64/HMI_Migration_Tool.exe"
if (-not (Test-Path -LiteralPath $appPath -PathType Leaf)) {
    throw "Pacote $appVersion ausente. Execute python tools/package.py na pasta do projeto."
}
Start-Process -FilePath $appPath -WorkingDirectory (Split-Path -Parent $appPath)
