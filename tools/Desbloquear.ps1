#Requires -Version 5.1

try {
    $packageDirectory = (Resolve-Path -LiteralPath (Split-Path -Parent $MyInvocation.MyCommand.Path) -ErrorAction Stop).ProviderPath
}
catch {
    Write-Warning ('Não foi possível localizar a pasta do pacote: {0}' -f $_.Exception.Message)
    exit 1
}

Write-Host 'Desbloqueio dos arquivos do HMI Migration Tool'
Write-Host ('Pasta do pacote: {0}' -f $packageDirectory)
Write-Host 'Somente a marca de download dos arquivos desta pasta será removida.'

$processedFiles = 0
$failedFiles = 0
$enumerationErrors = @()

Get-ChildItem -LiteralPath $packageDirectory -Recurse -File -Force -ErrorAction SilentlyContinue -ErrorVariable +enumerationErrors |
    ForEach-Object {
        $packageFile = $_
        try {
            $packageFile | Unblock-File -ErrorAction Stop
            $processedFiles++
        }
        catch {
            $failedFiles++
            Write-Warning ("Falha ao desbloquear '{0}': {1}" -f $packageFile.FullName, $_.Exception.Message)
        }
    }

foreach ($enumerationError in $enumerationErrors) {
    $failedFiles++
    Write-Warning ('Falha ao listar arquivos do pacote: {0}' -f $enumerationError)
}

Write-Host ("Arquivos processados: {0}. Falhas: {1}." -f $processedFiles, $failedFiles)
if ($failedFiles -gt 0) {
    Write-Warning 'Desbloqueio incompleto. Confira as falhas acima e tente novamente após corrigir o acesso aos arquivos.'
    exit 1
}

Write-Host 'Desbloqueio concluído. Abra HMI_Migration_Tool.exe para iniciar o aplicativo.'
exit 0
