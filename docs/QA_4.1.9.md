# Verificação da normalização na 4.1.9

## O que conferir na revisão

A mesma rotina prepara a prévia, a inspeção local e a imagem para exportação. O tratamento é automático. A tela original continua disponível para comparação.

| Elemento | Resultado esperado |
| --- | --- |
| Campo de estado | O campo fica vazio quando a moldura, a legenda ou tag e a leitura comprovam o estado. O nome do campo, a unidade e o contorno permanecem. |
| Faixa de sequência | Em `SEQ STATUS: SWLP PBE-4205C TRIPPED`, só a palavra final sai. A legenda, a identificação do equipamento e a moldura permanecem. |
| Placa PSD | A sigla fica escura sobre cinza claro. A moldura deve ter os quatro lados e a haste da válvula deve permanecer ligada ao símbolo. |
| Comandos das bombas | A posição de cada letra acompanha a origem. Em A e R acima de O, as letras aparecem diretamente sobre o fundo. Em U e R acima de O, a quarta posição continua vazia. |
| Abertura da válvula | O número sai e o símbolo de porcentagem permanece, inclusive junto a um indicador circular. |
| Título | A borda superior é contínua. O texto, a faixa e a área do processo conservam a posição. |
| MOS e limites L, LL, H e HH | Permanecem quando constam no original. |

O catálogo geométrico usa proporções de corpos, eixos e pontos de conexão para validar símbolos. A leitura do identificador ajuda a selecionar um candidato. O desenho da fonte precisa confirmar a forma. Um símbolo incompleto ou ambíguo pode exigir inspeção visual.

Confira também placas verticais, placas empilhadas e leituras duplicadas da mesma placa. Em imagens comprimidas, a normalização mede o contraste de cada compartimento a partir dos pixels de origem. Quando o OCR omite uma placa vermelha, a recuperação exige uma moldura, traços internos e uma haste central. Um recorte degradado pode continuar com letras pouco nítidas.

## Como interpretar a inspeção

Em `quality.json`, consulte `qa_gate.occurrences`. O identificador `region_uid` aponta para a região de origem. Os campos `source_ink` e `retained_ink` contam amostras de tinta escura na área interna. O cálculo compara a origem alinhada com os pixels finais. Esses números dependem da escala e da espessura dos traços.

| Resultado | Interpretação |
| --- | --- |
| `cleared` | A tinta original caiu para no máximo um quinto das amostras escuras. |
| `preserved` | A amostragem encontrou suporte para a unidade mantida. |
| `protected` | Outra região protegida cobre uma parte relevante da leitura. Confira a sobreposição. |
| `inconclusive` | A amostragem não basta para uma conclusão. A análise nativa e a conferência visual continuam relevantes. |
| `residual` | Uma leitura que deveria sair permaneceu com geometria e intensidade compatíveis com a origem. |
| `lost_unit` | A tinta da unidade desapareceu da área que antes tinha suporte suficiente. |

A lista `overlapping_labels` identifica rótulos coincidentes. A lista `inferred_state_fields` registra campos tratados como estados durante a renderização. Os rótulos e identificadores originais continuam disponíveis para o inventário. Os contadores de pixels protegidos restaurados e danificados são independentes.

Uma inspeção aprovada com referência parcial cobre somente os itens anotados e as verificações automáticas. A confirmação de cobertura completa exige uma referência integral. O relatório distingue `inspection_passed` de `normalization_verified`.

## Entrega do ZIP

Antes de concluir a exportação, o aplicativo reabre o pacote temporário e verifica nomes, quantidade de arquivos, dimensões e escala de cinza. O PNG decodificado deve reproduzir os pixels da renderização. O JPG deve corresponder à codificação feita para a mesma tela. A conferência de `Tags.xlsx` inclui as abas de tags e ocorrências e os vínculos com os arquivos de imagem. Se a conferência do pacote falhar, o arquivo temporário não substitui o destino.

## Teste local

Execute a suíte com `cargo test --workspace --locked --offline`. Para conferir um documento privado, use uma pasta de saída nova e o executável com os modelos locais. Por exemplo, em PowerShell, com a variável `$pdf` apontando para o documento Topside, execute

```powershell
& .\HMI_Migration_Tool.exe --inspect .\verificacao-263 --page 263 $pdf
```

Abra `normalized.png` e compare com `comparison-original.png`. Verifique os pontos críticos nas páginas 65, 85, 163, 173, 208, 233, 263 e 276. Esses números identificam exemplos de regressão e ficam fora das regras de produção.
