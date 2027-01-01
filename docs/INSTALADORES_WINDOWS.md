# Instalação e geração dos pacotes Windows

O app é de uso interno e requer Windows 10/11 x64. O portátil, o MSI e o Setup EXE usam o mesmo payload aceito pelo autoteste. O MSI instala para o usuário atual; o Setup contém esse MSI e mantém o mesmo escopo. Não são necessárias mudanças de ExecutionPolicy global, GPO ou registro para desbloquear o portátil.

A interface gráfica requer **OpenGL 2.0 ou superior**, fornecido pelo driver do ambiente. Forçar o processamento OCR em CPU não muda essa exigência. Os drivers gráficos usados exclusivamente pelo CI não integram o portátil nem os instaladores.

Desde a 4.1.3, MSI e Setup criam **HMI Migration Tool** na Área de Trabalho e no Menu Iniciar por padrão. O destino usa a pasta de Área de Trabalho definida pelo Windows para o usuário, inclusive quando redirecionada. O MSI é responsável pelos dois atalhos, pela reparação e pela remoção na desinstalação; a pasta de Área de Trabalho é preservada. O portátil apenas é extraído e não cria atalhos de instalação.

O Setup preserva o nome versionado do MSI incorporado. Assim, o nome de mídia registrado pelo Windows Installer corresponde ao MSI fornecido para manutenção; não há renomeação interna para um MSI genérico.

## Usar um pacote

- Portátil: desbloqueie o ZIP antes de extrair, execute `Desbloquear.cmd` e abra `HMI_Migration_Tool.exe`, conforme o [manual](../LEIA-ME.md).
- MSI: execute o arquivo `.msi` para instalar no perfil atual. Instalação silenciosa: `msiexec /i "<pacote>.msi" /qn /norestart`.
- Setup: execute `<pacote>_Setup.exe`. Para instalar silenciosamente em uma pasta específica, use `/S /D=C:\caminho com espaços\HMI Migration Tool`; `/D` precisa ser o último argumento.
- Desinstale por Aplicativos do Windows ou `msiexec /x "<pacote>.msi" /qn /norestart`.

Para reparar usando o MSI original, inclusive após instalar pelo Setup, use `msiexec /fvas "<pacote>.msi" /qn /norestart`. A opção `v` usa o pacote indicado como origem e atualiza o cache local do Windows Installer; `a` repõe os arquivos e `s` os atalhos. Isso permite usar a cópia preservada do MSI após o Setup encerrar sua extração temporária. Veja as [opções oficiais do Windows Installer](https://learn.microsoft.com/en-us/windows/win32/msi/command-line-options).

Mantenha o pacote completo. Os arquivos `.sha256` conferem os instaladores; `SHA256SUMS.txt` confere os arquivos do portátil. Os formatos não adicionam assinatura digital ao aplicativo; políticas corporativas continuam sendo aplicadas. Use os canais internos autorizados, compartilhamento corporativo ou Intune conforme o procedimento de TI.

## Gerar a partir do checkout

Requer as ferramentas de desenvolvimento descritas no [README](../README.md), .NET SDK para executar WiX e 7-Zip disponível como `7z` no PATH. As versões dos compiladores de instalador são **WiX 4.0.6** e **NSIS 3.13**.

```powershell
python tools/fetch_assets.py
python tools/package.py
python tools/provision_installers.py
python tools/installers.py
```

O provisionamento grava as ferramentas em `.dev/installer-tools`, sem instalá-las globalmente. WiX é obtido como ferramenta .NET com versão fixada. O ZIP oficial do [NSIS 3.13](https://sourceforge.net/projects/nsis/files/NSIS%203/3.13/nsis-3.13.zip/download) é conferido pelo SHA-256 `ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8` antes da extração.

O empacotador lê a versão de `Cargo.toml`. A receita de instaladores usa o diretório portátil correspondente, verifica cobertura e hashes de todo o manifesto e confere nome/versão/aprovação de `self-test.json`. Arquivos extras sem hash, conteúdo modificado e resultados de outra versão são recusados. Não há hash de uma release anterior nem caminho pessoal de ferramenta fixado na receita.

É possível fornecer ferramentas já instaladas por `--wix`, `--nsis` e `--seven-zip`, ou usar `WIX_EXE`/`NSIS_EXE`. `--package-dir` seleciona a origem verificada e `--output` seleciona o diretório de saída. A versão deve corresponder à do checkout.

Os arquivos são gerados em `release/`:

- `HMI_Migration_Tool_<versão>_Windows_x64_Portatil.zip`;
- `HMI_Migration_Tool_<versão>_Windows_x64.msi` e seu `.sha256`;
- `HMI_Migration_Tool_<versão>_Windows_x64_Setup.exe` e seu `.sha256`;
- `HMI_Migration_Tool_<versão>_Windows_x64_Installers.json` com hashes e verificações do payload.

Os logs e fontes intermediários ficam em `.dev/installer-build/`. A receita valida o MSI por ICE, extrai e compara todos os seus arquivos com a origem e extrai o Setup para verificar o MSI incorporado. O aviso ICE91 é esperado para o escopo exclusivamente por usuário; erros ICE interrompem o processo. O arquivo de fonte neutro pode produzir o aviso WiX de idioma padrão, sem mudar o payload.

## Plataforma e validação no CI

MSI e Setup leem `CurrentBuildNumber` da mesma chave de sistema e exigem build mínimo 10240, além de x64 e escopo por usuário. Isso evita depender exclusivamente das propriedades de versão em modo de compatibilidade do Windows Installer. A condição permite desinstalar um produto já instalado.

O [workflow](../.github/workflows/ci.yml) mantém fmt, Clippy, testes, auditorias de dependências e aceitação do portátil. Depois gera e valida MSI/Setup. Em uma VM Windows descartável, `tools/test_installers.ps1` instala cada formato em um caminho com espaços, verifica os hashes e os dois atalhos, executa o autoteste, remove o executável e um atalho, repara ambos, reconfere todo o payload e executa outro autoteste antes de desinstalar. A desinstalação deve remover o payload, os atalhos e os registros de instalação. Essa etapa gera o relatório `_InstallationTests.json`. O [fluxo local com Windows Sandbox](RELEASE_LOCAL_WINDOWS.md) executa esses mesmos testes sem depender do GitHub Actions e preserva os logs e hashes dos pacotes testados.

O teste de instalação deve rodar em runner/VM descartável com `RUNNER_TEMP` definido, pois faz instalação e desinstalação reais para o usuário do ambiente. Os testes Python de geração de receita e integridade não instalam o app.

O workflow adicional `installer-sources.yml` executa uma regressão rápida de nomes de mídia e manutenção dos atalhos usando um executável sintético, exclusivamente em VM descartável. Esse fixture não valida o app e não é publicado como pacote; a aceitação completa com OCR continua no workflow principal. Logs de diagnóstico do instalador são conservados como artefato separado.

O artefato `HMI-Migration-Tool-Windows-x64` reúne o portátil, MSI, Setup, checksums e relatórios. A geração de artefatos do CI é separada da publicação de uma release/tag no GitHub.
