# Revisão, resíduos e exportação — versão 4.1.6

Estado: validação local concluída antes da promoção para 4.1.6, com pipeline 24 e reconhecimento v22. Passaram 525 testes unitários e um CLI, as dez telas da amostra corrigida e cinco referências adicionais, com conversão e exportação reais. O modelo v12 mantém os mesmos pesos; as mudanças corrigem reconhecimento, geometria, limpeza e interface. A validação e a publicação dos pacotes 4.1.6 são identificadas nas [notas da versão](RELEASE_4.1.6.md) e no manifesto que acompanha a distribuição.

## Correções de fidelidade

| Problema | Causa e correção |
| --- | --- |
| Cores residuais e bloqueio de exportação divergiam da imagem final | A saída usa obrigatoriamente branco, preto e cinza, depois da restauração e reamostragem. O QA de cores avalia esses pixels finais. As verificações nativas de números, status, unidades e contornos permanecem independentes. |
| SBY/DTY continuavam visíveis | Eram classificados como rótulos. As ocorrências exatas reconhecidas são estados de retirada automática, inclusive em sessões legadas; a limpeza também retira sua placa. Texto descritivo maior e unidades não são promovidos a estados. |
| Números em tabelas de limites de nível permaneciam | Cabeçalho e pelo menos três linhas de limites identificam o contexto. Duas leituras concordantes e a projeção real da tinta separam sigla, número e unidade. Somente o número é retirado. |
| Campos de seletores pareciam estáticos por conter tags | Os campos claros comprovados de TRIP MULTIPLIER e STANDBY SELECTOR recebem papel dinâmico somente no render. Títulos, legendas, molduras e tags originais do inventário permanecem. |
| Placas UCP/LCP mantinham fundo escuro e letras claras | A transformação preserva a cobertura dos glifos no fundo claro e neutraliza o pequeno alerta interno, sem restaurar sua cor por engano. |
| Células de comando podiam receber letras de outra disposição | A posição na grade deixava de representar a letra real. A normalização usa os glifos da origem e não reescreve o texto OCR pela posição. |
| Indicadores vermelhos com glifo preto permaneciam ativos | A regra anterior procurava letras brancas junto a bombas. A nova análise exige tag, legenda alinhada e célula compacta comprovadas na origem; neutraliza o preenchimento e conserva glifo, contorno e proteções. |
| Uma leitura decimal permanecia parcialmente na imagem | A recuperação aceitava os dois últimos dígitos como leitura completa e limitava a largura da palavra. A janela usa o campo ancorado e elimina somente detecções concorrentes comprovadas, preservando a unidade. |
| Zero parcialmente preservado antes de `%` | A caixa da unidade continha parte do dígito. A separação prioriza os glifos reconhecidos, inclusive quando o espaço entre dígitos é maior que o espaço antes da unidade. Uma passagem de contraste mais alto pode separar pontes de antialiasing. |
| Percentuais compactos não conseguiam separar número e unidade | A mediana de um campo denso podia representar o cinza do glifo, em vez do fundo. O fundo vizinho só é reaproveitado quando também existe dentro do campo analisado. Continua proibida a divisão proporcional sem prova de tinta. |
| Um horário truncado protegia a leitura inteira | Um rótulo concorrente com prefixo incompleto impedia a retirada. A fusão elimina a sombra quando existe confirmação independente do horário completo. |
| Um temporizador `300 sec` permanecia | Texto explicativo contendo `<` era confundido com seta de paginação. Somente tokens de seta qualificam. `300` é tratado como leitura confirmada; `sec` e o texto explicativo são preservados. |
| `NaNppm` era interpretado como rótulo | O parser aceita o sufixo exato de uma unidade conhecida, sem transformar palavras arbitrárias em números. Número e unidade seguem separados e protegidos. |
| Bordas estáticas eram contadas como dígitos residuais | Caixas OCR altas incluíam o contorno do campo. A geometria vertical pode ser ajustada aos glifos completos de um campo claro, sem reduzir a extensão horizontal. O QA continua identificando dígitos que realmente permanecerem. |
| A borda de uma válvula era contada como parte de um percentual | Quando todos os dígitos estão comprovados e a unidade `%` é inequívoca, a continuidade do componente nas duas bordas da janela distingue o contorno invasor. Somente o contorno e seu antialiasing imediato entram na referência estrutural compartilhada; o preenchimento continua elegível ao clareamento. Restaurar um dígito real continua reprovando o QA. |
| Fragmentos ciano e pequenos cantos de outra cor permaneciam | A limpeza conserva a prova da moldura antes dos demais passes. Fragmentos só são retirados com contenção e alinhamento à moldura; um canto de outra cor exige contato com a moldura comprovada. Cores livres e proteções permanecem. |
| Faixa da estação recebia o cinza errado | A amostragem local podia escolher o preenchimento de uma seta vizinha. A remoção usa o fundo efetivo do canvas. |
| Botão `MANUAL` mantinha uma faixa escura | A amostragem confundia o relevo de seis pixels com a superfície do botão. O par AUTO/MANUAL e a moldura fechada autorizam amostrar além do relevo e clarear todo o preenchimento, preservando letras e contornos. |
| MOS desaparecia em algumas ocorrências | A diretriz atual mantém MOS. A política força preservação inclusive em sessões antigas e o render usa fundo 221, contorno 128 e letras escuras dentro da moldura comprovada, ajustando a polaridade original. A recuperação local reconhece placas fracas sem transformar geometria em texto inventado. |
| OCR perdia placas de inibição com baixo contraste | Molduras próximas a tags e leituras agendam reconhecimento local. Dois caminhos devem concordar em MOS, ASUO ou MSUO. O contraste muda apenas no recorte usado pelo OCR. MOS é mantido; os outros modos seguem a política de limpeza. Os recortes continuam limitados a 16 por lote. |
| A auditoria de muitas placas atingia o limite de memória | A referência de uma placa inteira usa limites, fundo e máscara de exclusão, em vez de duplicar cada ponto como coordenadas e RGB. O orçamento original de 200.000 pontos equivalentes permanece; a auditoria continua rejeitando letras fracas restauradas. |
| Seletores da estação permaneciam quando o OCR perdia os dois-pontos | O prefixo de controle só qualifica sem pontuação quando há dois botões distintos com molduras comprovadas. Um fragmento minúsculo de dois-pontos lido como 1 e a legenda vizinha pertencem somente à linha comprovada da estação. Títulos, setas e controles sem esse contexto permanecem protegidos. |
| NORMAL e TRIP permaneciam em campos discretos | Campo claro fechado e tag XY acima agendam uma segunda leitura. A concordância e a ausência de outra legenda no campo permitem classificá-los como estado dinâmico. NORMAL em prosa continua sendo rótulo. |
| Leituras com lph eram ignoradas | O reconhecedor lia Iph e o parser não conhecia lph. A gramática agora reconhece a unidade completa e sua confusão I/l; a geometria conserva as posições originais e a planilha usa lph. Não há substituição geral de letras. |
| O último 9 de 0.19 ficava protegido como unidade | Uma ponte de antialiasing dentro de mm/s reduzia a contagem de glifos e fazia o espaço entre dígitos parecer a separação da unidade. Um terceiro passe só prevalece quando recupera a contagem completa de caracteres; a unidade mantém sua tinta. |
| Traços vermelhos de leitura inválida escapavam ao OCR | A limpeza reconhece o marcador fino horizontal dentro de campo claro ancorado em tag. Retira somente seus pixels vermelhos e de antialiasing, mantendo unidade, moldura, proteções e linhas externas. Não cria uma leitura OCR fictícia. |
| Quadrados de tabelas tinham contornos pálidos e preenchimentos diferentes | Legendas de status e ao menos dois quadrados de tamanho e alinhamento compatíveis comprovam o conjunto. Os quatro lados recebem cinza 128 e o interior fica claro; quadrados isolados, texto, grade e proteções ficam fora da operação. |
| Leituras em metros não eram reconhecidas como valores | Campos claros associados a tags de nível exigem duas leituras concordantes, `m` minúsculo e separação comprovada pela tinta. Tons claros vizinhos são separados por componentes limitados, incluindo o campo sobre painel pálido. A unidade permanece protegida; `M` de modo e prosa não entram no vocabulário geral de comprimento. |
| Identificadores estáticos e notações de votação eram interpretados como leituras | O contexto completo da tabela e âncoras independentes conservam identificadores e votações. Um prefixo numérico concorrente só é descartado com prova do identificador completo, sem unidade, decisão manual ou proteção conflitante. |
| Um rótulo OCR duplicado impedia remover uma leitura confirmada | A fusão retira a sombra somente quando há reconhecimento independente, unidade e geometria concordantes. Isso corrigiu o decimal da amostra e uma sombra de modo operacional, preservando unidade e moldura. |
| Uma tela com muitos candidatos não conseguia concluir a preparação | A política de preenchimentos em fluxo v3 examina até 1024 propostas transitoriamente, mantendo o limite de 256 regiões aprovadas e 8.192.000 bytes para os índices do plano. O plano inteiro é validado antes de pintar; falha, NaN ou limite excedido não aplica um resultado parcial. Pesos, limiar 0,95, proteções e concorrência permanecem os mesmos. |
| Uma leitura vista somente na conferência secundária nunca chegava à recuperação | Um número forte reconhecido pela linha pode agendar um novo par de OCR dentro do campo comprovado. A unidade primária literal, a tinta e a tag continuam necessárias nos compostos; campos sem unidade têm prova própria. A pista secundária nunca é promovida a detector primário. |
| O sinal de um valor negativo ficava fora da janela de OCR | O recorte inclui o sinal explícito da pista forte, na mesma linha e dentro do campo, limitado a um glifo. Duas novas leituras ainda precisam concordar; a separação da unidade e as proteções de linhas permanecem. |
| Um percentual agrupado com A/M deixava de agendar a confirmação | A caixa longa do composto colocava seu centro no espaço entre a leitura e o comando. Caixas de caracteres reais, unidade e comando reconhecidos pelo detector e separação da tinta delimitam somente o prefixo da busca. O composto original só é retirado depois das duas novas leituras; a unidade e a detecção do comando permanecem. |
| O primeiro A/R mantinha preenchimento escuro apesar de um teste localizado passar | O teste com pixels e coordenadas exatos do aplicativo expôs uma coluna de canvas adicionada por arredondamento. Antes da inversão de contraste, o OCR usa somente o retângulo cinza fechado comprovado. A cópia preparada tem margem quieta; duas novas leituras reais precisam reconhecer A/R. A origem e as letras renderizadas continuam preservadas. |
| Um modo branco sobre cinza passava despercebido no OCR global | A busca inclui a distância real entre unidade e célula, com limites de ROI e glifo. Sem duas leituras, a célula continua sendo uma pendência localizada. Os vetos são aplicados antes do teto de candidatos, e o excesso de 32 ocorrências elegíveis sinaliza auditoria limitada. |
| O QA aprovava leituras não selecionadas ou marcadores que tinham virado cinza | Referências de tinta são capturadas na origem antes da limpeza. Números e estados obrigatórios não confirmados, células ainda não lidas e marcadores inválidos são verificados no raster nativo, com localização por UID ou coordenadas da fonte. A auditoria mantém o orçamento de memória. |
| Um cabeçalho de tabela era confundido com barra do aplicativo de origem | Uma faixa superior exige apoio coerente nas margens reais do display. A continuidade aceita pequenas interrupções de ícones; tabelas internas ficam fora dessa regra. A remoção de seletores exige os quadros físicos e preserva comandos, tags, unidades e escolhas manuais. |
| Um ponto de CTRL permanecia por uma caixa OCR duplicada | Uma sombra automática pequena só perde a proteção quando está inteiramente dentro de CTRL com dois-pontos reconhecido e dois quadros comprovados. Símbolos externos, comandos, Tag, Unit, segurança, decisões manuais e Manter continuam protegidos. |
| A regressão rejeitava desenhos válidos sem tags dentro do recorte | O contrato da planilha exige quatorze colunas e exatamente as linhas dos tags efetivos, inclusive zero. Identificadores de documento fora do display não são inventário de processo. A presença e a leitura do XLSX continuam obrigatórias. |

A política atual mantém sempre os alarmes L, LL, H e HH presentes na origem, inclusive ao retomar decisões antigas. MOS permanece em retângulo cinza claro, com letras escuras, inclusive ao retomar uma decisão antiga de remoção. Leituras confirmadas e os demais modos previstos continuam sujeitos à retirada automática. As unidades permanecem. A mudança invalida análises antigas pelos identificadores do pipeline 24 e do reconhecimento v22.

## Revisão e pendências

O Navegador de Pendências trabalha somente na tela em foco. Pendência anterior e Próxima pendência percorrem a mesma fila local, inclusive componentes de qualidade sem UID de OCR. A validação de exportação continua verificando todas as telas selecionadas.

Uma pendência localizada pisca na imagem original. O destaque não modifica a imagem normalizada nem o pacote. Causas globais sem localização não recebem uma caixa inventada. O editor não solicita coordenadas.

Os atalhos Alt+↑/↓ exigem foco na fila. O antigo bloqueio genérico de entrada de teclado também bloqueava esse foco válido; a condição foi substituída por verificações dos modais e do próprio foco. Os campos de edição continuam separados da navegação.

Aceitar análise confirma conteúdo estático; Remover aplica o tratamento comprovado da leitura ou estado. Remover resíduo registra uma decisão vinculada à origem e ao recorte e altera somente o componente cromático elegível. A decisão não apaga uma anotação para ocultar o problema nem dispensa o QA. Unidades, contornos e proteções continuam prevalecendo. Itens tratados recebem indicação visual distinta; desfazer reverte a operação.

As ferramentas Selecionar, Proteger área, Adicionar região e Mais ferramentas foram retiradas, com seus modos, handlers, criação de regiões, seleção retangular e caminhos exclusivos de edição pela imagem. Permanecem o enquadramento da etapa Delimitar, a navegação da comparação e o suporte do motor às proteções automáticas e de sessões antigas. As informações de preservação, regras e diagnóstico passaram para Ajuda.

## OCR e exportação

O OCR informa blocos e conferências efetivamente concluídos, com texto vermelho pulsante e barra sem animação circular. As mensagens são vinculadas ao trabalho e à revisão vigentes; cancelamento, troca de sessão e respostas atrasadas não devem atualizar outra análise. Ao concluir o reconhecimento da tela em foco, o app abre Original e Normalizada em dois painéis. O operador pode escolher Comparação depois.

Uma preparação cancelada pode mostrar a origem sem reiniciar o reconhecimento. Uma solicitação comum de prévia que encontrar análise ausente ou origem alterada também fica restrita à imagem original; a fila de preparação continua responsável por iniciar o OCR.

A etapa Exportar limita a largura do conteúdo e organiza cartões de PNG, JPG e XLSX com alturas consistentes. Em janelas estreitas, os cartões ficam empilhados e o resumo tem rolagem própria. Uma única ação Exportar ZIP, no rodapé persistente, escolhe o destino. O cabeçalho ocupa a altura natural de seus controles, conservando espaço para o corpo da aplicação. O pacote inclui PNG sem perdas e JPG de qualidade 100 por tela, além de Tags.xlsx consolidado com os tags lidos por OCR, leituras originais, unidades associadas e coordenadas.

## Aceite da amostra corrigida

A página marcada FUTURE foi excluída por solicitação do operador e substituída por novo sorteio, com título conferido. As outras nove entradas foram mantidas. A exclusão está registrada separadamente das correções: a página retirada não conta como conversão aprovada nem como bloqueio corrigido. Sementes, origens, imagens, arquivos exportados e hashes ficam no relatório local privado.

A suíte completa do pipeline 24 e reconhecimento v22 passou em 525 testes unitários, sem falhas, com 21 contratos locais ignorados na execução padrão, e um teste CLI. O grupo de recuperação passou em 19 testes, e o de fusão em 24. O replay com engines e caixas de caracteres reais também passou: uma pista secundária agenda a verificação, mas somente dois novos OCRs podem confirmar a retirada.

As dez telas ativas passaram pelo QA e geraram dez ZIPs, cada um com PNG sem perdas, JPG de qualidade 100 e Tags.xlsx. O PNG de cada ZIP é idêntico à prévia; PNG e JPG têm 3072 × 1806 px e somente tons de cinza. As planilhas totalizam 343 tags e mantêm as quatorze colunas previstas. Uma tela tem zero tags dentro do recorte: sua planilha contém o cabeçalho, sem linhas inventadas.

Os 407 oráculos independentes de pixels, metadados e arquivos passaram. Os dez PNGs também são idênticos aos arquivos da inspeção visual dirigida anterior, cuja conclusão foi reaproveitada somente depois de comparar hash, geometria e fonte. O relatório distingue essa inspeção de visão geral e detalhes selecionados das verificações automáticas; não afirma inspeção visual integral de cada pixel.

As cinco referências adicionais também passaram pelo QA e pela exportação. Em três delas, passaram mais treze oráculos de números, sinais, unidades, molduras e controle superior. Os quatorze controles incluem três positivos e onze negativos; estes reprovaram corretamente restaurações de resíduos e exclusões indevidas. Nenhum bloqueio de QA foi dispensado e nenhuma exportação foi forçada.

| Verificação final | Resultado |
| --- | --- |
| `cargo +1.99.1-x86_64-pc-windows-msvc fmt --all -- --check` | Aprovado. |
| `cargo +1.99.1-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings` | Aprovado, 16,83 s. |
| `cargo +1.99.1-x86_64-pc-windows-msvc test --workspace --locked`, com otimização local do pacote de testes | 525 unitários e um CLI aprovados; zero falhas. Os 21 testes de fontes/ambientes específicos ficam ignorados no padrão; os contratos pertinentes foram executados separadamente. |
| Grupos dirigidos de recuperação e fusão | 19 e 24 testes aprovados. Estão incluídos na suíte completa; não são somados a ela. |
| Replay da agenda e recuperação com OCR real | Aprovados, preservando engines, caixas de caracteres e prefixo assinado reais. |
| `--self-test` | 17 verificações aprovadas no executável final. |
| `preparation_reuses_ocr_for_preview_and_png_export --ignored` | Aprovado com OCR real, retomada, reaproveitamento e paridade do PNG. |
| Contrato real de PDF, OCR, conversão e exportação | Dez casos da amostra e cinco referências adicionais aprovados, com cache novo por caso e no máximo dois workers. |
| Oráculos privados independentes | 407 na amostra, treze em três referências adicionais e quatorze controles aprovados: três positivos e onze negativos. |
| `python -m unittest discover -s tools` | 17 aprovados durante a rodada; os utilitários Python versionados não foram alterados depois. |
| `python tools/fetch_assets.py --offline` e `python tools/check_neutrality.py --repo` | Aprovados no fechamento. |

A execução usa Rust 1.99.1 MSVC, `CARGO_INCREMENTAL=0`, dois jobs e duas threads de teste. A otimização do pacote é configurada por `--config 'profile.test.package.hmi-migration-tool.opt-level=2' --config 'profile.test.package.hmi-migration-tool.debug=0'`. Executáveis imutáveis, caches novos, fontes, imagens e logs da repetição final ficam em `.dev/red-trip-118`, ignorado pelo Git. Tentativas com falha permanecem como diagnóstico e não entram nos totais de aceite.

O OCR real e o modelo treinado v12 estavam disponíveis e foram exercitados em CPU. GPU/DirectML, Narrador, outras máquinas e tarefas com operadores não foram validados nesta rodada. As dependências não mudaram. Esses resultados antecedem a promoção de versão; audit/deny, CI e aceite dos instaladores da 4.1.6 são registrados separadamente na distribuição. Os resultados históricos abaixo permanecem identificados como anteriores.

O modelo v12 conserva os mesmos pesos e limiar 0,95. A execução aplica orçamentos explícitos de propostas, memória e concorrência. A aprovação da amostra depois das correções mede regressões nesses casos; não representa treinamento nem validação inédita de um modelo.

## Diagnóstico anterior à correção da amostra

O sorteio congelado incluiu cinco telas de cada documento de referência. As amostras conhecidas do conjunto anterior e as quatorze referências dirigidas foram excluídas antes do sorteio. A primeira execução teve cinco contratos de exportação aprovados; a repetição após as correções teve oito. As dez entradas permaneceram as mesmas e produziram imagens finais em cinza. Como a amostra orientou correções, a repetição é uma regressão, sem alegação de validação inédita ou treinamento do modelo.

Nos oito ZIPs disponíveis, a conferência independente reabriu PNG, JPG e Tags.xlsx. O PNG confere com a prévia em todos os pixels; o JPG é monocromático e tem 3072 × 1806 px; a planilha contém as quatorze colunas previstas. O contrato Rust também verifica os textos originais, unidades, arquivos e coordenadas do inventário efetivo, além de impedir OCR repetido na exportação de uma revisão compatível.

Nesse diagnóstico, dois casos permaneceram bloqueados: um por tinta residual real em uma leitura inválida próxima de `%`; outro por falso positivo que confundia o cabeçalho estático de uma tabela com a barra superior do aplicativo de origem. A reprodução independente confirmou o segundo defeito e a remoção dos controles na região examinada. Nenhum bloqueio foi dispensado e nenhuma exportação foi forçada.

A inspeção visual daquele diagnóstico encontrou achados em nove das dez telas, inclusive nas oito aprovadas pelo QA: números curtos e limites inferiores de tabelas, estados NORMAL/TRIP não reconhecidos, marcadores de leitura inválida que ficaram cinza, controles superiores e um grupo A/R ainda escuro. Eram limites do reconhecimento e do QA naquele momento; aquelas conversões não receberam aprovação visual. Unidades, identificadores e contornos foram conferidos em regiões dirigidas, sem comprovar preservação integral de todos os pixels estáticos. Um caso apresentava contador de arestas estáticas verificadas igual a zero, registrado como lacuna de cobertura.

| Verificação do diagnóstico anterior | Resultado observado |
| --- | --- |
| `cargo +1.99.1-x86_64-pc-windows-msvc fmt --all -- --check` | Aprovado. |
| `cargo +1.99.1-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings` | Aprovado, 22,83 s. |
| Suíte unitária compilada pelo Cargo, executada integralmente no mesmo binário verificado | 499 aprovados, zero falhas e 20 ignorados, 131,30 s. Contratos dependentes de ambiente são executados separadamente. |
| Suíte CLI | Um teste aprovado, zero falhas, 2,51 s. |
| `python -m unittest discover -s tools` | 17 aprovados, 13,564 s. Não houve mudança Python depois dessa execução. |
| `python tools/fetch_assets.py --offline` | Aprovado. |
| `python tools/check_neutrality.py --repo` | Aprovado. |
| `--self-test` | 17 verificações aprovadas. |
| `preparation_reuses_ocr_for_preview_and_png_export --ignored` | Aprovado, com OCR real, retomada, reaproveitamento e paridade do PNG. |
| Cinco referências dirigidas afetadas pelas correções finais do motor | QA, exportação e oráculos privados de unidades, contornos e tabelas aprovados. |
| Composição do cabeçalho, rodapé e corpo | Regressão aprovada nas quatro etapas, dois idiomas, dois temas e duas dimensões: 32 combinações. A ação única de exportação permanece no viewport. |
| `--ui-smoke`, execução final concluída | 23 capturas nativas, sem erros e sem gravar preferências. Conferência visual de revisão, editor, exportação e janela mínima; verificações adicionais comprovam conteúdo no corpo e ação visível no rodapé. |
| Paridade após as últimas mudanças de interface | Zero pixels alterados em uma referência real, contrato PNG/ZIP/XLSX aprovado e 111 arquivos do motor conferidos sem alteração. |

A compilação local usa Rust 1.99.1 MSVC, `CARGO_INCREMENTAL=0`, dois jobs, duas threads de teste e otimização nível 2 do pacote em teste. O log da primeira invocação completa perdeu trechos durante uma interrupção do serviço de ferramentas. Por isso a suíte inteira e a CLI foram repetidas no mesmo binário compilado, com logs completos separados; os totais acima pertencem a essa repetição.

As capturas nativas também revelaram um defeito real de layout: o cabeçalho centralizado consumia toda a altura disponível e ocultava o corpo. A composição foi corrigida e ganhou a regressão das 32 combinações. Uma primeira tentativa de captura posterior terminou no utilitário de screenshot do backend gráfico, com largura de leitura zero; a repetição do mesmo executável concluiu as 23 capturas. As execuções incompletas foram preservadas como diagnóstico e não contam como aceite.

O relatório comparativo, a semente, os hashes das origens, as dez imagens, as oito exportações e os achados visuais ficam em `.dev/red-trip-118`, ignorado pelo Git. Os pesos v12 e as dependências não mudaram. O modelo incorporado foi exercitado em CPU; GPU/DirectML, Narrador, outras máquinas e preferência de operadores continuam sem validação nesta rodada. Audit/deny não foram repetidos com uma base atualizada; seus resultados anteriores abaixo são históricos. Não houve execução do CI remoto, publicação ou alteração dos instaladores.

## Validação anterior e limites

Os resultados abaixo pertencem à rodada anterior e são preservados como histórico. Os resultados correntes estão em [Aceite da amostra corrigida](#aceite-da-amostra-corrigida); a aprovação automática isolada não equivale à ausência de erros semânticos.

| Verificação | Resultado |
| --- | --- |
| `cargo +1.99.1-x86_64-pc-windows-msvc fmt --all -- --check` | Aprovado. |
| `cargo +1.99.1-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings` | Aprovado. |
| `cargo +1.99.1-x86_64-pc-windows-msvc test --workspace --locked` com otimização local do pacote de testes | 456 testes unitários e 1 CLI aprovados, sem falhas; 19 testes dependentes de ambiente ficam fora da execução padrão. Os contratos locais pertinentes são executados separadamente. |
| `python -m unittest discover -s tools` | 17 testes aprovados. |
| `python tools/fetch_assets.py --offline` | Arquivos de execução conferidos. |
| `python tools/check_neutrality.py --repo` | Aprovado. |
| `preparation_reuses_ocr_for_preview_and_png_export --ignored` | OCR real, retomada, reaproveitamento e PNG aprovado. |
| `--self-test` | 17 verificações offline aprovadas, incluindo OCR de imagem/PDF, PNG/JPG, Excel, cancelamento e fidelidade. |
| `--ui-smoke` | 23 capturas nativas em português/inglês e temas claro/escuro; sem erros e sem gravar preferências. |
| Auditoria de dependências e licenças | `cargo-audit` 0.23.0 e `cargo-deny` 0.22.2 aprovados com a base local em modo offline e os avisos já permitidos pelo projeto. Não houve alteração das dependências. |

Na execução local da suíte Rust foram usados `CARGO_INCREMENTAL=0`, `CARGO_BUILD_JOBS=2`, `RUST_TEST_THREADS=2` e `--config 'profile.test.package.hmi-migration-tool.opt-level=2' --config 'profile.test.package.hmi-migration-tool.debug=0'`. São os mesmos testes funcionais, com otimização para as operações de imagem. Os testes que exigem origem real foram executados separadamente.

| Página local da rodada anterior | QA final | PNG do ZIP | JPG | Linhas em Tags.xlsx |
| --- | --- | --- | --- | --- |
| 118 | Aprovado, sem resíduos ou danos detectados | Idêntico à prévia | 3072 × 1806 px | 61 |
| 139 | Aprovado, sem resíduos ou danos detectados | Idêntico à prévia | 3072 × 1806 px | 31 |
| 268 | Aprovado, sem resíduos ou danos detectados | Idêntico à prévia | 3072 × 1806 px | 72 |

Na rodada anterior, nas três páginas, o teste também confirmou o texto original, unidades e coordenadas esperados na planilha, a ausência de bloqueios e o reaproveitamento do OCR na exportação. Uma contagem independente encontrou zero pixels vermelhos fortes nas três imagens finais, sem as exclusões semânticas do QA do aplicativo.

A comparação com as imagens originais alinhadas examinou 138 ocorrências de unidades/alarmes e 30.619 pixels de traço neutro, sem detectar perda. Na página 268, a conferência adicional antes da redução de escala encontrou os mesmos bytes nos 49.703 pixels de traço de 66 unidades/alarmes. O QA dessa página verificou 402.482 pixels protegidos e 120.829 pixels de arestas estáticas, sem danos detectados. As regressões negativas continuam reprovando dígitos reais restaurados e não aceitam texto cortado como prova estrutural.

Os marcadores de confirmação usam texto e cor, sem o caractere que aparecia como quadrado na fonte instalada. As alterações de MOS, tabelas de status e campos citadas nessa etapa pertenciam ao pipeline 20. A execução completa e a amostra corrente estão discriminadas acima, sem atribuir uma nova execução dirigida a toda referência histórica.

As origens, sessões e capturas de cliente permanecem em diretórios locais ignorados pelo Git. Não são distribuídas com o aplicativo. Testes locais de CPU não certificam GPU/DirectML ou outros computadores. A aprovação das amostras não substitui a conferência de documentos ainda não examinados.

Esta rodada não executou o CI remoto nem publicou novos pacotes. As verificações offline de dependências usam uma base já disponível; não substituem a atualização dessa base no CI.

## Arquivos alterados

O índice inclui as alterações acumuladas deste checkout, preservadas durante a rodada. Documentos de cliente, imagens comparativas e logs de execução ficam em `.dev`, ignorado pelo Git.

- [CHANGELOG.md](../CHANGELOG.md)
- [Cargo.toml](../Cargo.toml)
- [Cargo.lock](../Cargo.lock)
- [LEIA-ME.md](../LEIA-ME.md)
- [README.md](../README.md)
- [assets/i18n-en-US.json](../assets/i18n-en-US.json)
- [docs/CORRECOES_REVISAO_E_FIDELIDADE.md](../docs/CORRECOES_REVISAO_E_FIDELIDADE.md)
- [docs/ESTADO_ATUAL.md](../docs/ESTADO_ATUAL.md)
- [docs/RELEASE_4.1.6.md](../docs/RELEASE_4.1.6.md)
- [docs/AVALIACAO_UX_ATUAL_E_DIRETRIZ.md](../docs/AVALIACAO_UX_ATUAL_E_DIRETRIZ.md)
- [docs/REFERENCIAS_MERCADO_E_MELHORIAS.md](../docs/REFERENCIAS_MERCADO_E_MELHORIAS.md)
- [docs/INTEGRACAO_MODELO_V12.md](../docs/INTEGRACAO_MODELO_V12.md)
- [docs/GUIA_DE_USO.md](../docs/GUIA_DE_USO.md)
- [docs/USER_GUIDE.md](../docs/USER_GUIDE.md)
- [docs/UX_TELA3_REV02_IMPLEMENTACAO.md](../docs/UX_TELA3_REV02_IMPLEMENTACAO.md)
- [src/app.rs](../src/app.rs)
- [src/app_canvas.rs](../src/app_canvas.rs)
- [src/app_elements.rs](../src/app_elements.rs)
- [src/app_export_ui.rs](../src/app_export_ui.rs)
- [src/app_preparation.rs](../src/app_preparation.rs)
- [src/app_regression.rs](../src/app_regression.rs)
- [src/app_review_editor.rs](../src/app_review_editor.rs)
- [src/app_review_problems.rs](../src/app_review_problems.rs)
- [src/app_review_ui.rs](../src/app_review_ui.rs)
- [src/app_review_workspace.rs](../src/app_review_workspace.rs)
- [src/app_review_workspace_tests.rs](../src/app_review_workspace_tests.rs)
- [src/app_session.rs](../src/app_session.rs)
- [src/app_workflow.rs](../src/app_workflow.rs)
- [src/audit_fixes.rs](../src/audit_fixes.rs)
- [src/cv/readout.rs](../src/cv/readout.rs)
- [src/experion_theme.rs](../src/experion_theme.rs)
- [src/experion_theme/borders.rs](../src/experion_theme/borders.rs)
- [src/experion_theme/qa_locations.rs](../src/experion_theme/qa_locations.rs)
- [src/experion_theme/station_controls.rs](../src/experion_theme/station_controls.rs)
- [src/export.rs](../src/export.rs)
- [src/help_ui.rs](../src/help_ui.rs)
- [src/model.rs](../src/model.rs)
- [src/inventory.rs](../src/inventory.rs)
- [src/neutral_fill.rs](../src/neutral_fill.rs)
- [src/neutral_fill/controller.rs](../src/neutral_fill/controller.rs)
- [src/neutral_fill/tests.rs](../src/neutral_fill/tests.rs)
- [src/numeric.rs](../src/numeric.rs)
- [src/ocr.rs](../src/ocr.rs)
- [src/ocr/discrete_fields.rs](../src/ocr/discrete_fields.rs)
- [src/ocr/fusion.rs](../src/ocr/fusion.rs)
- [src/ocr/fire_zones.rs](../src/ocr/fire_zones.rs)
- [src/ocr/level_tables.rs](../src/ocr/level_tables.rs)
- [src/ocr/modes.rs](../src/ocr/modes.rs)
- [src/ocr/overrides.rs](../src/ocr/overrides.rs)
- [src/ocr/paddle.rs](../src/ocr/paddle.rs)
- [src/ocr/progress.rs](../src/ocr/progress.rs)
- [src/ocr/readouts.rs](../src/ocr/readouts.rs)
- [src/ocr/side_readings.rs](../src/ocr/side_readings.rs)
- [src/preferences.rs](../src/preferences.rs)
- [src/processing.rs](../src/processing.rs)
- [src/processing/faceplate.rs](../src/processing/faceplate.rs)
- [src/processing/field_markers.rs](../src/processing/field_markers.rs)
- [src/processing/framed_status.rs](../src/processing/framed_status.rs)
- [src/processing/geometry.rs](../src/processing/geometry.rs)
- [src/processing/noise_regression.rs](../src/processing/noise_regression.rs)
- [src/processing/numeric_geometry.rs](../src/processing/numeric_geometry.rs)
- [src/processing/pump_states.rs](../src/processing/pump_states.rs)
- [src/processing/positions.rs](../src/processing/positions.rs)
- [src/processing/regression.rs](../src/processing/regression.rs)
- [src/processing/review_cleanup.rs](../src/processing/review_cleanup.rs)
- [src/processing/selectors.rs](../src/processing/selectors.rs)
- [src/processing/selector_fields.rs](../src/processing/selector_fields.rs)
- [src/processing/status_boxes.rs](../src/processing/status_boxes.rs)
- [src/processing/v12_acceptance.rs](../src/processing/v12_acceptance.rs)
- [src/processing/validation.rs](../src/processing/validation.rs)
- [src/processing/unresolved.rs](../src/processing/unresolved.rs)
- [src/review.rs](../src/review.rs)
- [src/safety.rs](../src/safety.rs)
- [src/session.rs](../src/session.rs)
- [src/ui_kit.rs](../src/ui_kit.rs)
- [src/worker.rs](../src/worker.rs)
- [src/self_test/rendering.rs](../src/self_test/rendering.rs)
- [src/ui_kit/neumorphic.rs](../src/ui_kit/neumorphic.rs)
- [templates/preferences.example.json](../templates/preferences.example.json)
- [templates/README.md](../templates/README.md)
- [templates/session.example.pivision](../templates/session.example.pivision)
