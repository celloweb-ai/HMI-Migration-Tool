# HMI Migration Tool 4.1.10

## Instalação no Windows 10 ou 11 x64

Escolha uma opção e compare o SHA-256 do arquivo baixado com a entrada correspondente em `SHA256SUMS.txt`.

- **ZIP portátil** — desbloqueie o ZIP nas propriedades do Windows, extraia todo o conteúdo em uma pasta nova e abra `HMI_Migration_Tool.exe`. Mantenha as DLLs e os modelos junto ao executável.
- **MSI** — instale pelo Windows Installer para o usuário atual.
- **Setup EXE** — siga o assistente de instalação para o usuário atual.

## O que mudou

- **Revisão da tela atual.** Abra **Mostrar revisão** para percorrer as decisões. Os motivos relativos ao mesmo elemento aparecem juntos. O destaque na original mostra onde conferir a mudança. Os avisos técnicos ficam separados das decisões sobre a imagem.
- **Manter ou remover.** Escolha **Manter na imagem** para conservar o elemento. Para retirar uma leitura ou um estado, confira a área destacada e use **Remover da imagem** quando disponível. A prévia e a verificação de qualidade são atualizadas após a decisão.
- **Validação do lote.** Se aparecer **Revisar bloqueio**, abra a ocorrência indicada. Em leituras como `12,5 bar`, use **Separar valor e unidade** e confira a separação antes de remover apenas o número. Se restarem apenas avisos, você pode consultá-los ou prosseguir para exportação.
- **Normalização.** O pipeline 36 aprimora a remoção de estados em campos variáveis e de valores junto às unidades, inclusive após `SET @`. A conferência visual inclui o símbolo `%` junto a válvulas, as placas PSD, as letras em tríades espelhadas e a borda superior do título.
- **Nome do ZIP.** A sugestão usa a origem, a página ou a quantidade de telas, a data e a hora. Um exemplo é `HMI_Painel_p0003_20261228-153000.zip`. Para várias origens, o nome começa por `HMI_Lote_`. Você pode editá-lo antes de salvar.

## Ao retomar uma sessão

Mantenha os documentos de origem acessíveis. Confira os recortes e os ajustes salvos, compare os dois painéis e valide o lote antes de exportar. Use **Ctrl+Z** para desfazer a última alteração.

Consulte o [guia de uso](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.10/docs/GUIA_DE_USO.md) e o [roteiro de verificação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.10/docs/QA_4.1.10.md).
