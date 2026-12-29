# Verificação da versão 4.1.10

Este roteiro descreve os critérios de aceitação do pipeline 36. Para comparar resultados, use o mesmo executável, os mesmos modelos, as mesmas origens e os mesmos recortes em toda a amostra. Registre o SHA-256 do executável e o resultado de cada verificação.

## Decisões e bloqueios

1. Selecione duas telas, delimite os recortes e aguarde a preparação. Confira a original e a normalizada lado a lado. Abra **Mostrar revisão**.
2. Na tela com várias decisões, use **Próxima** e **Anterior**. O destaque na original deve acompanhar o item selecionado. Mude de tela e confira se a lista passa a mostrar apenas os itens daquela tela.
3. Em um campo como `12,5 bar`, use **Manter na imagem** e confira se o campo permanece inteiro. Desfaça com **Ctrl+Z**. Para retirar a leitura, use **Separar valor e unidade** quando necessário. Confirme a separação e escolha **Remover da imagem**. Confira se apenas `12,5` saiu e se a decisão aplicada aparece na lista.
4. Teste uma retirada numérica sem confirmação dos dígitos ou da separação da unidade. **Revisar bloqueio** deve abrir a ocorrência correspondente. Conserve o campo ou corrija a análise e aguarde a nova validação. Confira também os bloqueios das outras telas.
5. Com apenas avisos, confira **Revisar avisos** e **Continuar com avisos**. Uma falha de preparação exige corrigir a causa e tentar novamente. Verifique se as orientações técnicas aparecem separadas das decisões sobre a imagem.

## Comparação visual

Inspecione a imagem em tamanho real e amplie os detalhes. Confira também os elementos vizinhos e as áreas em que nenhuma alteração era esperada.

| Exemplo na origem | Resultado esperado |
| --- | --- |
| `SET @ 12,5 barg`, `5 DegC`, `8 m3/hr` | Apenas o valor sai. O prefixo, a unidade completa e o contorno permanecem. |
| `0%` junto à válvula | O zero sai. O símbolo `%` permanece na posição original. Uma válvula sem porcentagem na origem continua sem o símbolo. |
| `NORMAL`, `HEALTHY`, `ICSS` ou `ENABLE` em campo de estado confirmado | O interior fica limpo, sem manchas ou faixas escuras. A legenda fixa, a tag, as divisórias e as linhas de processo ficam intactas. |
| Placa PSD | Letras escuras, fundo claro, quatro lados contínuos e haste ligada à válvula. |
| Tríades de comandos, inclusive espelhadas | Letras legíveis sobre o fundo, nas posições de origem. A quarta posição fica vazia. |
| Limites fixos L, LL, H e HH | Os limites que constam na origem continuam legíveis. |
| Título e controles da estação | A borda superior da faixa fica contínua. A retirada dos controles e da paginação preserva o título e os identificadores do processo. |

## Inspeção local

Em um ambiente de desenvolvimento com as dependências locais, execute `cargo test --workspace --locked --offline`. Para inspecionar uma página, abra o PowerShell na pasta do portátil com os modelos disponíveis. Substitua o caminho do PDF e o número da página.

```powershell
$destino = Join-Path $env:TEMP ("hmi-" + [guid]::NewGuid())
& .\HMI_Migration_Tool.exe --inspect $destino --page 1 .\exemplo.pdf
```

Compare `comparison-original.png` e `normalized.png`. Em `quality.json`, examine `qa_gate` e suas ocorrências. Verifique visualmente resíduos (`residual`), perda de unidade (`lost_unit`) e casos sem evidência suficiente (`inconclusive`). Registre também defeitos visíveis que o relatório deixou passar e bloqueios sem defeito correspondente.

O campo `inspection_passed` informa o resultado das verificações aplicáveis. Para interpretar `normalization_verified`, confira a [cobertura da referência de OCR](COBERTURA_OCR.md). Com uma referência parcial, limite a conclusão aos itens conferidos.

## Exportação e distribuição

Exporte duas vezes e confira o nome sugerido para cada ZIP. Abra os pacotes e compare os pixels do PNG com a prévia aprovada. Confira a escala de cinza, as dimensões, o JPG e os vínculos em `Tags.xlsx`. As leituras originais associadas às tags devem continuar na planilha. O destaque da revisão deve ficar fora das imagens.

Para verificar o portátil e os instaladores MSI e EXE, siga o [fluxo local de distribuição no Windows](RELEASE_LOCAL_WINDOWS.md).
