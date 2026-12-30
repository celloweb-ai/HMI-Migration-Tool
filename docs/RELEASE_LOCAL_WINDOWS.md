# Release local e testes em uma VM Windows

O fluxo usa o computador Windows para compilar e o Windows Sandbox para instalar
e remover o aplicativo. Nao depende do GitHub Actions. O Sandbox precisa estar
habilitado e qualquer reinicio solicitado pelo Windows precisa ser concluido.
`tools/enable_windows_sandbox.ps1` habilita o recurso em uma sessao elevada,
registra o resultado e nunca reinicia o host automaticamente.

## Compilar e empacotar

Use uma arvore Git limpa, Rust 1.99.1 MSVC, Python e os compiladores de instalacao
documentados em [Instaladores Windows](INSTALADORES_WINDOWS.md). No repositorio:

```powershell
$env:RUSTUP_TOOLCHAIN = '1.99.1-x86_64-pc-windows-msvc'
if (git status --porcelain) { throw 'Conclua ou isole as alteracoes antes do release.' }
python tools/fetch_assets.py --offline
if ($LASTEXITCODE) { throw 'Recursos locais ausentes ou divergentes.' }
powershell.exe -NoProfile -File tools/build.ps1
if ($LASTEXITCODE) { throw 'Falha na compilacao ou nos testes.' }
python tools/accept_preparation.py
if ($LASTEXITCODE) { throw 'Falha no contrato com OCR real.' }
python tools/package.py
if ($LASTEXITCODE) { throw 'Falha no portatil ou em seu autoteste.' }
python tools/installers.py --seven-zip 'C:\Program Files\7-Zip\7z.exe'
if ($LASTEXITCODE) { throw 'Falha na geracao/verificacao dos instaladores.' }
```

As auditorias `cargo audit` e `cargo deny --locked check` continuam sendo
necessarias para a publicacao. Use as versoes fixadas no workflow do projeto.
O [inventário de manutenção por alvo](DEPENDENCIAS_WINDOWS.md) executa a primeira
auditoria com uma cópia temporária atualizada da base RustSec.
Os pacotes ja publicados nao precisam ser reconstruidos para testar sua instalacao.

O empacotador confere os hashes dos modelos e aguarda estabilidade dos metadados
das copias antes do autoteste original. Ele nao enfraquece a guarda de revisao
do OCR nem transforma falhas em aprovacoes.

## Executar o ciclo real de instalacao

```powershell
$version = '4.1.7'
$commit = '59b3e7d0c811f51256f645f4fd403add399a8ecd'
$session = '.dev/installer-vm-' + [guid]::NewGuid().ToString('N')
python tools/local_release.py test-installers `
  --packages 'D:\Projects\Pi Vision\Publicados\HMI Migration Tool 4.1.7' `
  --version $version --source-commit $commit --session $session
if ($LASTEXITCODE) { throw 'A VM nao concluiu os testes com sucesso. Consulte a sessao.' }
```

Para outra versao, informe a pasta e o commit dos binarios correspondentes.
O comando recusa uma pasta de evidencia existente. `--prepare-only` prepara os
arquivos sem executar nem aprovar testes. Para iniciar uma sessao preparada:

```powershell
python tools/local_release.py run --session $session
```

A VM recebe somente os tres pacotes e os dois scripts, em um mapa somente para
leitura, e uma pasta dedicada para resultados. Rede, area de transferencia,
audio, video, impressoras e GPU virtual ficam desativados. Os pacotes sao
copiados para o disco local da VM. Nenhum PDF, credencial ou diretorio do
repositorio e compartilhado com o convidado.

O script recusa o host fisico e uma instalacao preexistente. Para MSI e Setup:

1. Instala em um caminho com espacos e confere todos os arquivos por SHA-256.
2. Executa o autoteste do aplicativo e confere os dois atalhos.
3. Remove o executavel e um atalho da instalacao de teste.
4. Repara a partir do MSI original, confere novamente todos os hashes e executa
   outro autoteste.
5. Desinstala e verifica a remocao do payload, dos atalhos e dos registros de
   versao e pasta de instalacao.

Os processos possuem tempo limite e nunca solicitam reinicio. A VM e encerrada
somente depois de gravar o recibo final e as evidencias. O host nao e reiniciado.

## Conferir e anexar as evidencias

```powershell
python tools/local_release.py collect --session $session
python tools/local_release.py publish-evidence --session $session `
  --destination 'D:\Projects\Pi Vision\Publicados\HMI Migration Tool 4.1.7' `
  --github-repo celloweb-ai/HMI-Migration-Tool
```

`collect` revalida o identificador da execucao, a VM distinta do host, os tres
pacotes, as duas rotas, os quatro autotestes, os logs e os hashes de cada
evidencia. Nao aceita um resumo aprovado sem esses arquivos.

`publish-evidence` acrescenta relatorios e um ZIP de evidencias com o identificador
da execucao no nome. Recusa destinos com binarios diferentes e nunca substitui
os pacotes, a tag ou atestados anteriores. O parametro GitHub e opcional; quando
usado, o CLI envia somente os novos atestados e verifica os hashes na API.
Uma pasta sincronizada com o Google Drive pode receber esses mesmos arquivos;
a confirmacao remota da sincronizacao deve ser feita separadamente.

## Resultado da versao publicada 4.1.7

Em 26/12/2026, a execucao `4b3b670c69234e878c25434157211601` concluiu as duas rotas
no Windows Sandbox (Windows build 26100), entre 22:41:16 e 22:51:37 UTC. Os
739 arquivos foram conferidos em cada instalacao e reparo. Os quatro autotestes
executaram os mesmos 17 controles do portatil. Todos os dez processos terminaram
com codigo zero; as duas desinstalacoes foram aprovadas. Foram preservados 36
arquivos de evidencia. O SHA-256 do recibo final e:

`fc2ccac2747345940e6b3a139104cd742f8a1e4a719a6921fa7bf069f4e57ed9`.

Esse resultado se refere aos binarios publicados da 4.1.7, com origem no commit
`59b3e7d0c811f51256f645f4fd403add399a8ecd`. Nao valida automaticamente uma
candidata de pipeline posterior que mantenha o mesmo numero de versao.
