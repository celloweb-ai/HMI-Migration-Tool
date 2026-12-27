# Correções de QA do pipeline 30

A contagem considera os motivos de `qa_gate.reasons`. Cada tela conta uma vez em cada motivo. A quantidade de ocorrências desempata motivos com a mesma abrangência e a mesma unidade de medida. O relatório mantém separadas as contagens de pixels, leituras e componentes.

## Critérios da conversão

A referência de projeto G18, revisão AB1, descreve a apresentação operacional. A conversão prepara uma imagem estática para edição. A escolha de limpar leituras e cores de estado decorre das opções da ferramenta. Uma imagem exportada com avisos ainda requer revisão de engenharia.

| Motivo | Critério de correção | Referência no G18 |
| --- | --- | --- |
| Tinta em leitura | Separar o número da unidade, da borda da célula e das legendas de controle. Remover o traço residual apenas em leituras autorizadas. | pp. 114, 132 e 137 |
| Vermelho residual | Verificar forma, traços internos, fundo e proteção. Preservar a letra de uma placa em vídeo inverso e os contornos de indicadores. Tratar franjas RGB de letras pela luminância. | pp. 103–111, 158–159, 163 e 276 |
| Contorno alterado | Medir as paredes do indicador de nível, preservar a linha de instrumento junto ao alarme e limitar o quadro de uma placa de intertravamento. | pp. 189–190, 194–210 |
| Componente acima do limite de preenchimento | Reconhecer o conjunto da válvula, as linhas de processo e os dois botões da seleção de autoridade antes de propor um preenchimento. | pp. 187–188, 194–210, 251 e 263 |
| Leitura sem confirmação | Exigir unidade conhecida e tag próxima. Reunir fragmentos apenas com duas releituras locais concordantes da fonte, cada uma com confiança mínima de 0,95. | pp. 114, 132 e 137 |

As duas releituras usam o mesmo motor em versões distintas do recorte, a original e uma com contraste reforçado. A verificação externa de texto, posição, classe e ação continua dependendo do inventário de referência. As leituras dirigidas complementam o OCR e mantêm separadas as escolhas manuais.

## Como conferir

1. Reabra a sessão, reprocesse as telas a partir dos documentos de origem e execute a [inspeção com referência](COBERTURA_OCR.md).
2. Leia os motivos, regiões e componentes em `quality.json`. Em `neutral_fill_trace.oversized`, o campo `total` conta as pendências. Os campos `static_symbols`, `intact_rules` e `neutralized_bars` registram as estruturas identificadas. Um candidato sem prova geométrica continua sujeito ao limite de 100 × 160 pixels.
3. Compare a imagem de origem, as etapas de limpeza e a imagem normalizada. Confira a continuidade de linhas, letras, molduras e unidades no tamanho de saída.
4. Exporte o lote conforme [Revisão e exportação](REVISAO_E_EXPORTACAO.md). Confira os avisos por tela, a planilha de tags e a igualdade entre cada PNG e sua prévia.

A mudança de versão invalida o cache anterior. O modelo de preenchimento continua na versão 12. Os critérios de aprovação do QA permanecem ativos. As pendências de inspeção e os avisos de exportação são informados em separado.
