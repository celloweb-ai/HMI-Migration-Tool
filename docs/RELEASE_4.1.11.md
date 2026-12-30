# HMI Migration Tool 4.1.11

## O que mudou

- **Campos de leitura.** O pipeline 38 melhora a remoção de números, sinais, estados e seleções em campos claros e invertidos. Preserva as unidades, o sinal de percentual junto às válvulas e a indicação de ajuste em textos como `SET @`.
- **Alarmes e comandos.** A verificação distingue legendas fixas de estados variáveis e confere as marcações L, LL, H e HH, as votações de alarme e as letras dos comandos.
- **Contornos.** A limpeza usa a geometria dos botões da estação para preservar linhas do desenho. O QA verifica bordas, molduras e traços junto aos comandos para reduzir liberações e bloqueios indevidos.
- **Preparação e exportação.** A sugestão de recorte e a leitura dos títulos foram revistas. Ao abrir uma sessão anterior, confira a nova prévia e valide o lote antes de exportar.

## Como instalar no Windows 10 ou 11 x64

Escolha um formato e compare o SHA-256 do arquivo baixado com o valor em `SHA256SUMS.txt`.

- **ZIP portátil** — desbloqueie o arquivo nas propriedades do Windows, extraia todo o conteúdo em uma pasta nova e abra `HMI_Migration_Tool.exe`. Mantenha as DLLs e os modelos junto ao executável.
- **MSI** — instale para o usuário atual pelo Windows Installer.
- **Setup EXE** — siga o assistente para instalar para o usuário atual.

Consulte o [guia de uso](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.11/docs/GUIA_DE_USO.md) e os [critérios de verificação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.11/docs/QA_4.1.11.md). Com uma referência de OCR parcial, a conferência cobre apenas os elementos documentados.
