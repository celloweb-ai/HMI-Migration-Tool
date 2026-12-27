# Verificação do pipeline 28

Esta revisão local atualiza o reconhecimento para v28 e a política do controlador de preenchimentos para v5. O modelo v12, o limiar de inferência e os orçamentos de processamento permanecem iguais. Refaça a análise e confira a revisão antes de exportar. Mantenha uma cópia das sessões anteriores.

## O que comparar

- Em um campo de porcentagem molar, confira a leitura e a unidade separadamente. As grafias mol %, mole% e mole % também são reconhecidas. Preserve a unidade impressa e verifique a evidência do campo antes de tratar os dígitos.
- Confira o número curto centralizado na célula cinza de contagem de MOS. A evidência inclui a legenda, a geometria, a leitura independente e a tinta dentro da célula. Conserve os números dos sistemas, a descrição e a placa MOS. Verifique a continuidade da borda superior quando uma faixa de alarme passar sobre a caixa.
- Compare os controles de estação e as abas de navegação com o original. Verifique o limite da faixa, os dois botões ao lado da legenda de controle e todos os elementos de processo próximos.
- Em um cruzamento com moldura colorida, compare o traço central e suas duas extremidades. A recomposição depende da continuidade na origem e de traços neutros alinhados. Uma abertura na origem deve permanecer aberta.
- Em uma barra de nível já limpa, confira as duas laterais escuras e a uniformidade de todo o interior. Um resíduo ou um contorno alterado impede essa classificação.

## Como interpretar a inspeção

Use o [guia de revisão](REVISAO_E_EXPORTACAO.md) e a [CLI de inspeção](REMEDIACAO_PIPELINE_27.md). Compare a mesma página física, o mesmo recorte e o mesmo formato de saída. Para uma nova amostra, separe previamente páginas de controle que não participarão do ajuste. Registre os resultados bloqueados junto com os que passaram.

O arquivo `quality.json` inclui `neutral_fill_trace` quando a etapa de preenchimento está ativa. Em `oversized`, as posições usam [x, y, largura, altura] em pixels da imagem preparada, antes do encaixe final. Cada lista registra até 256 locais. Um excedente que não possa ser documentado reprova a inspeção e gera aviso na exportação.

| Campo | Interpretação |
| --- | --- |
| `intact_rules` | Traços estruturais finos e contínuos sobre fundo claro, com os pixels da fonte preservados. Podem ter um pequeno recorte quadrado de canto ou uma marca perpendicular curta. |
| `neutralized_bars` | Barras verticais estreitas com conteúdo cinza uniforme na origem, clareado integralmente antes do modelo e com ambas as bordas escuras intactas. |
| `total` e `areas` | Quantidade de componentes ainda sem resolução e primeiras posições com área em pixels. Se o total for positivo, a etapa descarta o plano de preenchimentos, o QA registra a falha e a tela pode ser exportada com aviso. |

As duas primeiras categorias não solicitam inferência nem alteram pixels. O motivo fica disponível para conferência. A inspeção também verifica as pendências regionais e o efeito da seleção de valores. Usar apenas `qa_gate.passed` pode ocultar pendências. Confira `inspection_passed`, o código de saída e a comparação visual. A aprovação de engenharia continua separada.
