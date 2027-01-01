# Verificação da versão 4.1.14

Este roteiro cobre o pipeline 42 da versão 4.1.14. Confira o campo `pipeline_version` na raiz de `quality.json`. Para comparar resultados, use o mesmo executável, os mesmos modelos, as mesmas origens e os mesmos recortes em toda a amostra. Registre o SHA-256 do executável e o resultado de cada verificação.

Em um controlador com SP e PV, verifique um número unido ao A em fundo invertido. Confirme a remoção apenas dos dígitos e do separador, preservando A, %, os dois rótulos e a moldura. Repita sem evidência do par de linhas e confira que a regra não separa uma identificação estática.

## Controles da estação

Confira uma linha com dois botões junto de CTRL e leituras duplicadas de um deles. A limpeza deve retirar os botões e o prefixo, sem alterar o título, o aviso ao lado, as unidades ou os contornos do processo. Se um nome de botão permanecer visível depois da limpeza do par, o QA deve indicar a região. Uma legenda isolada com a mesma palavra continua na imagem. Respeite a decisão explícita de manter o elemento.

## Decisões e bloqueios

1. Selecione duas telas, delimite os recortes e aguarde a preparação. Confira a original e a normalizada lado a lado. Abra **Mostrar revisão**.
2. Na tela com várias decisões, use **Próxima** e **Anterior**. O destaque na original deve acompanhar o item selecionado. Mude de tela e confira se a lista passa a mostrar apenas os itens daquela tela.
3. Em um campo como `12,5 bar`, use **Manter na imagem** e confira se o campo permanece inteiro. Desfaça com **Ctrl+Z**. Para retirar a leitura, use **Separar valor e unidade** quando necessário. Confirme a separação e escolha **Remover da imagem**. Confira se apenas `12,5` saiu e se a decisão aplicada aparece na lista.
4. Teste uma retirada numérica sem confirmação dos dígitos ou da separação da unidade. **Revisar bloqueio** deve abrir a ocorrência correspondente. Conserve o campo ou corrija a análise e aguarde a nova validação. Confira também os bloqueios das outras telas.
5. Com apenas avisos, confira **Revisar avisos** e **Continuar com avisos**. Uma falha de preparação exige corrigir a causa e tentar novamente. Verifique se as orientações técnicas aparecem separadas das decisões sobre a imagem.
6. Confira o bloqueio de integridade em um lote com duas telas. Se uma delas tiver perda confirmada de unidade ou dano a pixels protegidos ou de contorno estático, o lote inteiro deve ficar bloqueado, mesmo que a outra tela esteja pronta. Corrija a causa, repita a preparação e valide antes de exportar.
7. Interrompa a preparação com o painel recolhido. Use **Retomar preparação** e confira se as telas prontas foram reaproveitadas. Em seguida, escolha **Validar após a preparação** e confirme que a validação começa apenas quando todas as telas estiverem prontas.
8. Reabra uma sessão com seleção descontínua e confira se o foco está em uma tela selecionada. No campo **Texto reconhecido**, use **Alt+↓** e **Alt+↑**. Cada atalho deve percorrer uma decisão. Um rascunho alterado deve exigir uma escolha antes da troca.

## Comparação visual

Abra o guia de uso e deixe a janela aberta por vários quadros. Percorra os capítulos em português e inglês, reduza a janela para 640 × 480 e volte ao tamanho normal. A ação Fechar deve permanecer inteira dentro da área visível e responder ao clique; o conteúdo longo deve rolar dentro do guia. O estado “ajuda aberta” sozinho não comprova a disponibilidade dessa ação.

Inspecione a imagem em tamanho real e amplie os detalhes. Confira também os elementos vizinhos e as áreas em que nenhuma alteração era esperada.

| Exemplo na origem | Resultado esperado |
| --- | --- |
| `SET @ 12,5 barg`, `5 DegC`, `8 m3/hr` | Apenas o valor sai. O prefixo, a unidade completa e o contorno permanecem. |
| `0%` junto à válvula | O zero sai. O símbolo `%` permanece na posição original. Uma válvula sem porcentagem na origem continua sem o símbolo. |
| `NORMAL`, `HEALTHY`, `ICSS` ou `ENABLE` em campo de estado confirmado | O interior fica limpo, sem manchas ou faixas escuras. A legenda fixa, a tag, as divisórias e as linhas de processo ficam intactas. |
| Placa PSD | Letras escuras, fundo claro, quatro lados contínuos e haste ligada à válvula. |
| Tríades de comandos, inclusive espelhadas | Letras legíveis sobre o fundo, nas posições de origem. A quarta posição fica vazia. |
| L, LL, H e HH | Preservar as letras em alarmes ativos e limites fixos. Verificar também a unidade L e as abreviações de comando. |
| Votação e legendas fixas | Preservar 1oo2, 2oo2 e ALARM quando impressos. Apagar ALARM dentro de um campo de estado confirmado. |
| Tabela de níveis | Retirar só os números dos ajustes identificados. Preservar as siglas, os índices das linhas, as unidades e os traços da tabela. |
| Texto técnico | Manter letras como o B em TRAIN B. A posição na mesma linha e a proximidade da legenda distinguem o sufixo de um modo isolado. |
| Título e controles da estação | A borda superior da faixa fica contínua. A retirada dos controles e da paginação preserva o título e os identificadores do processo. |
| `N_PERM` ou `N_REACT` com sublinhado na borda inferior | O estado e o sublinhado saem. Se o traço encobria uma borda contínua comprovada pelas laterais, todos os pixels da faixa restaurada e das duas extremidades devem ter o mesmo tom que as laterais. Uma linha transversal impede a reconstrução. |
| Valor de abertura separado pelo OCR, como `97` e `%` | Conferir o último traço do número, as duas alças e a diagonal do símbolo. A borda de um ícone vizinho não faz parte do percentual. |
| Quadro de sequência | Os índices e os títulos permanentes das etapas permanecem. Conferir a continuidade dos quatro lados de cada quadro. O número em um campo de execução à direita da legenda correspondente é variável. |
| Ícone de alarme sobre um motor | Remover o ícone, conferir o arco e o pedestal, preservar letras de comando. Uma sobreposição de OCR não autoriza a apagar uma unidade de engenharia ou uma decisão manual. |
| Ícone de alarme atravessado por uma tubulação comprovada nas duas laterais | Preservar a linha completa, inclusive dentro do ícone. Conferir a retirada do aro e dos pixels suavizados em vários tons, sem confundir esses pixels com a tubulação. |

Para reproduzir um lote, preserve o PDF, a página, o recorte, os parâmetros e os modelos de OCR de cada execução. Verifique o SHA-256 do executável antes e depois de cada página. Uma mudança de binário durante o teste exige repetir o lote com uma única compilação. Para testar o reconhecimento use uma pasta de cache vazia por página.

Compare também recortes do PNG com a origem, inclusive onde a inspeção automática passou. Uma região alterada por si só não comprova a correção. Confira o elemento retirado e as estruturas que deveriam permanecer. Registre separadamente coberturas integrais, amostras transcritas e páginas sem referência de OCR. A aprovação de uma amostra não autoriza marcar a normalização como integralmente verificada.

## Inspeção local

Para inspecionar uma página, abra o PowerShell na pasta do portátil com os modelos disponíveis. Substitua o caminho do PDF e o número da página.

```powershell
$destino = Join-Path $env:TEMP ("hmi-" + [guid]::NewGuid())
& .\HMI_Migration_Tool.exe --inspect $destino --page 1 .\exemplo.pdf
```

Compare `comparison-original.png` e `normalized.png`. Em `quality.json`, examine `qa_gate` e suas ocorrências. Verifique visualmente resíduos (`residual`), perda de unidade (`lost_unit`) e casos sem evidência suficiente (`inconclusive`). Registre também defeitos visíveis que o relatório deixou passar e bloqueios sem defeito correspondente.

O campo `inspection_passed` informa o resultado das verificações aplicáveis. Confira também `applied_actions` por identificador da região. Compare a ação solicitada com `proof`, a evidência observada nos pixels finais. Qualquer identificador em `ocr_coverage.material_unverified` impede `normalization_verified`, mesmo com uma lista textual completa. Consulte a [cobertura da referência de OCR](COBERTURA_OCR.md). Com uma referência parcial, limite a conclusão aos itens conferidos.

## Exportação e distribuição

Exporte duas vezes e confira o nome sugerido para cada ZIP. Abra os pacotes e compare os pixels do PNG com a prévia aprovada. Confira a escala de cinza, as dimensões, o JPG e os vínculos em `Tags.xlsx`. As leituras originais associadas às tags devem continuar na planilha. O destaque da revisão deve ficar fora das imagens.

Confira o relatório da tentativa atual. Uma exportação parcial ou uma falha deve aparecer antes de qualquer resultado anterior. Após um bloqueio de integridade, verifique que nenhum novo ZIP foi gravado. Confira se um pacote preexistente permaneceu intacto.

Para verificar o portátil e os instaladores MSI e EXE, siga o [guia dos instaladores Windows](INSTALADORES_WINDOWS.md).

## Cores e decisões por ocorrência

Confira componentes compactos verdes e azuis sem papel estático comprovado, antes de considerar a ausência de cor na saída como prova de limpeza. Unidades, identificadores, legendas e tubulações mantidas devem continuar intactos. Quando houver pendência, compare o componente na origem e escolha a ação correspondente; uma decisão sobre um componente não autoriza outro componente desconectado.

Em uma solicitação de limpeza com várias ocorrências, provoque uma falha de limite em uma ocorrência posterior. A imagem inteira deve conservar o estado anterior à solicitação. Corrija a causa antes de tentar de novo; nenhuma parte inicial do lote deve aparecer como aplicada.

Ao importar documentos ou um inventário, confira os avisos de capacidade e a revisão da origem. Renomear um aviso ou receber uma nova origem exige validar o pacote novamente. Uma importação recusada deve preservar o projeto anterior e seus identificadores.
