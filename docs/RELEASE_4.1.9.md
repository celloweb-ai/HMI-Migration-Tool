# HMI Migration Tool 4.1.9

## Instalação no Windows 10 ou 11 x64

Escolha uma das três opções. Antes de abrir o arquivo, compare seu SHA-256 com a entrada correspondente em `SHA256SUMS.txt`.

- **ZIP portátil** — desbloqueie o ZIP nas propriedades do Windows, extraia todo o conteúdo em uma nova pasta e abra `HMI_Migration_Tool.exe`. Mantenha as DLLs e os modelos na pasta extraída.
- **MSI** — instale o aplicativo para o usuário atual pelo Windows Installer.
- **Setup EXE** — use o assistente para instalar o aplicativo para o usuário atual.

## O que mudou

- **Idioma** — escolha Português (Brasil) ou English (US) em Preferências. Os menus, as mensagens e o guia de uso acompanham a seleção. O texto dos documentos, as tags e as unidades permanecem no idioma original.
- **Símbolos e conexões** — a normalização confere a forma dos símbolos e a posição das conexões na origem. A revisão das placas PSD considera os quatro lados da moldura. Nas bombas com A e R acima de O, as letras ficam diretamente sobre o fundo.
- **Leituras e estados** — a limpeza separa dígitos próximos do símbolo de porcentagem, trata resíduos de temporizadores e distingue estados variáveis de legendas fixas. Em SEQ STATUS, a retirada do sufixo TRIPPED preserva a identificação do equipamento.
- **Revisão** — a inspeção compara cada leitura verificada com a imagem final, registra sobreposições de rótulos e sinaliza indícios de resíduos ou perda de unidades.
- **Exportação** — antes de entregar o ZIP, o aplicativo confere as imagens e a planilha `Tags.xlsx` no arquivo temporário. O PNG preserva os pixels da prévia. A cópia JPG é opcional.

## Ao retomar uma sessão

Mantenha os arquivos originais acessíveis e salve uma cópia da sessão antes de atualizar. Se o aplicativo pedir nova análise, confirme o recorte e aguarde o reconhecimento. Confira a comparação em dois painéis e abra **Mostrar revisão** para consultar os avisos de cada tela.

## Como conferir o resultado

Compare as unidades, os contornos e as conexões com o original na escala de destino. A verificação do pacote confere a integridade dos arquivos. Os avisos de análise continuam disponíveis quando você escolhe **Continuar com avisos**. Revise-os antes de usar o fundo no PI Vision.

Consulte os [critérios de normalização e inspeção](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.9/docs/QA_4.1.9.md) e o [guia de uso](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.9/docs/GUIA_DE_USO.md).
