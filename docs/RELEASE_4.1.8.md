# HMI Migration Tool 4.1.8

## Instalação no Windows 10 e 11 x64

Escolha **uma** das três opções. Confira o SHA-256 do download em `SHA256SUMS.txt` antes de executar o aplicativo ou o instalador.

- **ZIP portátil** — desbloqueie o ZIP nas propriedades do Windows, extraia todo o conteúdo para uma pasta nova e abra `HMI_Migration_Tool.exe`. Mantenha as DLLs e os modelos na pasta extraída.
- **MSI** — use o Windows Installer para uma instalação gerenciada.
- **Setup EXE** — execute o assistente de instalação do Windows.

## O que mudou

O pipeline 34 melhora a leitura de valores com sinal e da unidade `scfh`. O tratamento de BAD, LL e AUTO usa o contexto da imagem para distinguir legendas, limites fixos e indicações ativas. A limpeza passou a proteger melhor ilustrações e contornos. O modelo de preenchimento ONNX v12 foi mantido.

A revisão permite comparar o original e o fundo normalizado e consultar os avisos antes de exportar. A planilha `Tags.xlsx` acompanha as imagens PNG e JPG. A ajuda abre com **F1**.

## Ao reabrir uma sessão

Guarde uma cópia da sessão anterior e mantenha as origens disponíveis. O reconhecimento foi atualizado para a geração 32. Refaça a análise, confira as decisões compatíveis recuperadas e valide a prévia antes de exportar. Verifique especialmente as unidades, os contornos e os campos que receberão dados no PI Vision.

## Verificação

A regressão do pipeline 34 antes do empacotamento cobriu 45 telas e 240 ocorrências de referência, com cobertura variável por tela. Consulte o [relatório de validação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.8/docs/QA_PIPELINE_34.md) para conhecer os critérios e os limites da amostra.
