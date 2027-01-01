# Estado atual — HMI Migration Tool

## Versão 4.1.14

Integração seletiva a partir da 4.1.13, preservando seus contratos e os pesos do modelo v12. Renderização 42, reconhecimento 41, sessão 37 e cache de miniaturas 36 têm limites independentes. A revisão da interface vincula o executável aos estados capturados; a limpeza cromática deve concluir o plano inteiro antes de aplicar qualquer alteração.

Os [critérios de QA](QA_4.1.14.md) e as [notas desta revisão](RELEASE_4.1.14.md) delimitam os contratos. Os manifestos que acompanham a distribuição registram a origem, os hashes e os ensaios efetivamente realizados. Resultados de uma versão anterior não validam automaticamente esta revisão. A tag e os instaladores 4.1.13 são preservados.

## Histórico da 4.1.13

A revisão exige a mesma imagem RGB na prévia e na exportação. Sessões antigas podem exigir nova aprovação. Ao transferir uma sessão com a demonstração, leve o arquivo de apoio com o sufixo `.demo.jpg` junto do projeto. O cache de OCR sem prova de integridade é refeito. A retomada de um lote de QA também verifica o PNG, o relatório, a origem, a referência e os recursos usados na execução.

O **pipeline 41** controla a normalização, a aprovação da revisão e a inspeção do resultado. O reconhecimento de páginas usa a revisão 40 e o formato da sessão permanece na revisão 36. Para comparar execuções da mesma versão do aplicativo, confira `pipeline_version` no nível principal de `quality.json` e registre o SHA-256 do executável. Abra a sessão e valide o lote novamente se a aprovação anterior estiver desatualizada.

O QA bloqueia o pacote inteiro ao confirmar perda de um limite de alarme ou de uma unidade, alteração de pixels protegidos ou dano a um contorno estático. Evidência insuficiente exige conferência e impede atestar a normalização completa. A [cobertura do OCR](COBERTURA_OCR.md) explica como comparar a intenção de remoção com a evidência na imagem final.

Na revisão, **Retomar preparação** recupera o trabalho após uma pausa. **Revisar bloqueio** leva à ocorrência correspondente. Confira o [fluxo de revisão e exportação](REVISAO_E_EXPORTACAO.md) e os [critérios de verificação atuais](QA_4.1.13.md).

## Histórico da 4.1.11

Na **versão 4.1.11** publicada, o pipeline 38 reforça a separação entre números e unidades, a limpeza de estados em campos variáveis e a preservação dos contornos. A revisão reúne as decisões da tela atual. Ao validar o lote, **Revisar bloqueio** abre a ocorrência que exige correção. Confira a nova prévia antes de avançar.

Consulte as [notas da versão](RELEASE_4.1.11.md) e os [critérios de verificação da distribuição](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/v4.1.11/docs/QA_4.1.11.md). Os resultados das versões anteriores se aplicam apenas às compilações indicadas.

## Histórico da 4.1.9

Na **versão 4.1.9**, a normalização usa a geometria dos símbolos para conferir formas e conexões. A inspeção compara as leituras e unidades com os pixels finais. O aplicativo também verifica as imagens e a planilha dentro do ZIP temporário. Consulte as [notas da versão](RELEASE_4.1.9.md), os [critérios de inspeção](QA_4.1.9.md), a [cobertura do OCR](COBERTURA_OCR.md) e o [fluxo de revisão e exportação](REVISAO_E_EXPORTACAO.md).

## Histórico da 4.1.8

A **versão 4.1.8** usa o pipeline 34, o cache de reconhecimento v32 e o modelo de preenchimento v12. Veja as [notas dessa distribuição](RELEASE_4.1.8.md) e a [regressão do pipeline 34](QA_PIPELINE_34.md). Os resultados históricos correspondem à compilação indicada em cada registro.

## Histórico da 4.1.7

**Versão 4.1.7:** pipeline 25 e reconhecimento v23. Na validação local anterior à promoção, passaram 551 testes unitários, um CLI, 17 testes Python e dez telas dirigidas com OCR e exportação reais. Veja [correções, comandos, achados e limites](CORRECOES_OCR_SETPOINTS_E_REVISAO.md) e as [notas da distribuição](RELEASE_4.1.7.md).

Em 26/12/2026, os binários publicados da 4.1.7 concluíram também o ciclo real de instalação, reparo do executável e dos atalhos, quatro autotestes e desinstalação no Windows Sandbox, pelas rotas MSI e Setup EXE. Os 739 arquivos conferiram em cada fase. O [fluxo local](RELEASE_LOCAL_WINDOWS.md) preserva recibos, logs e hashes e dispensa o GitHub Actions para esses ensaios. Isso não valida automaticamente uma candidata de pipeline posterior com o mesmo número de versão.

A versão **4.1.7** usa pipeline **25** e reconhecimento **v23**. A versão anterior 4.1.6 usa pipeline 24 e reconhecimento v22; a 4.1.5 usa pipeline 18 e reconhecimento v10. O modelo v12 continua incorporado ao executável, sem mudança de pesos. Veja o [contrato do modelo](INTEGRACAO_MODELO_V12.md).

As correções abrangem leituras truncadas, estados digitais, placas e letras de comando, além da retirada do número após SET @. A rodada inclui campos numéricos invertidos, tabelas com NLL1/NLL2/NLL3 e quadrados de diagnóstico. A compilação otimizada passou com **551 testes unitários**, um CLI e dez telas dirigidas com OCR e exportação reais; os dez ZIPs incluem PNG, JPG e Excel, totalizando 391 registros de tags. Veja o [registro de implementação e validação](CORRECOES_OCR_SETPOINTS_E_REVISAO.md). A origem dos arquivos e os testes de cada distribuição constam no manifesto. Na promoção 4.1.7, o CI foi impedido por cobrança ou limite de gastos da conta; os pacotes são compilados e verificados localmente, com os limites descritos nas notas da versão.

## Amostra aleatória dos documentos de referência

Foram sorteadas cinco telas por documento, sem reposição, excluindo previamente as amostras conhecidas do conjunto anterior e as quatorze referências dirigidas. Após confirmar o título FUTURE, o operador excluiu uma página e solicitou outro sorteio. A substituta foi conferida antes da análise; as outras nove entradas foram mantidas. O sorteio original, a exclusão, a nova semente, as imagens comparativas e os logs permanecem em diretório local privado, ignorado pelo Git.

O diagnóstico anterior produziu oito ZIPs e revelou resíduos adicionais, inclusive em casos aprovados pelo QA. As correções posteriores abrangem leituras secundárias, campos curtos, limites de tabelas, células A/R, modos não lidos e controles superiores. A amostra ativa agora gera dez ZIPs aprovados, com PNG idêntico à prévia, JPG e Excel de quatorze colunas, totalizando 343 tags. Os dez PNGs são idênticos aos arquivos da inspeção visual dirigida; os contratos e 407 oráculos foram repetidos no executável final. A página FUTURE excluída não conta como conversão aprovada nem como bloqueio corrigido. A repetição mede regressões nesses casos; não representa validação inédita nem treinamento do modelo.

O QA guarda referências de tinta antes da limpeza, verifica também leituras obrigatórias não confirmadas e localiza células ainda não lidas. A amostragem de arestas tem cobertura efetiva nos desenhos examinados e mantém seu limite de memória. Cabeçalhos internos são distinguidos das barras da estação. Os oráculos independentes conferem tinta, unidades, molduras e identificadores na fonte; aprovação automática isolada continua sem certificar todos os detalhes semânticos de um documento novo.

A revisão guiada, a exportação e a janela mínima foram conferidas em 23 capturas nativas concluídas, além das regressões de composição. O corpo da aplicação e a ação de exportar permanecem visíveis. Não foram medidos preferência dos operadores, desempenho em GPU/DirectML ou funcionamento com Narrador.

## Desenvolvimento da revisão UX Rev02

O [PR #5](https://github.com/celloweb-ai/HMI-Migration-Tool/pull/5), integrado à main, estabeleceu a base da revisão com pipeline **18**. Essa implementação reuniu fila única, editor direto, rascunhos transitórios, escopo explícito, causas de qualidade localizadas e ajustes de lote com prévia local. A separação entre número e unidade passa a compartilhar o contrato de geometria e a excluir espaços da contagem de tinta.

A validação anterior da UX passou com **408 testes unitários**, **1 teste CLI**, **17 testes Python**, dois contratos de OCR executados separadamente e **23 capturas nativas**. Consulte [arquivos, comandos, resultados e limites](UX_TELA3_REV02_IMPLEMENTACAO.md). A integração v12 conserva essas mudanças. O [treinamento posterior](AVALIACAO_SEGMENTACAO_RESIDUAL.md) altera apenas a cabeça de preenchimentos; não retreina o OCR.

## Fluxo e saída

A validação inicial da integração v12 passou em 422 testes unitários, um CLI e 42 testes Python.
As 40 referências conferiram pixel a pixel nas imagens nativas e finais; uma
verificação independente confirmou os 80 arquivos RGB completos. As duas
referências com ganho do modelo e QA aprovado exportaram PNG/JPG e Excel com
44 e 22 tags, preservando leituras originais, unidades e geometria. Não houve
regressões nas aprovações: 21 telas prontas e 19 telas com pendências preexistentes.
O autoteste do executável e o contrato de reaproveitamento de OCR também
passaram. Consulte os [resultados e limites](INTEGRACAO_MODELO_V12.md).

Na importação direta de três PDFs locais, os três casos passaram no QA e
exportaram PNG/JPG/Excel com 23, 44 e 14 linhas de tags. Os dois bloqueios do
terceiro caso eram pontas de sinais tracejados incluídas nas caixas OCR. A
correção conserva essas arestas também no passe de conclusão dos glifos e não
relaxa os limiares de resíduos. O modelo continua sem alterar pixels nessa tela.
Veja [causa e regressões](CORRECAO_CONTORNOS_E_NAVEGACAO_4.1.5.md).
A rodada de contornos e navegação superior passou em 424 testes unitários,
um CLI e 42 testes Python, com Clippy, assets offline e neutralidade aprovados.

**Selecionar telas → Delimitar → Revisar → Exportar.** Confirmar recortes inicia a preparação automática, priorizando o foco. Comparações prontas são liberadas por tela. O OCR ativo usa indicador vermelho pulsante e barra de progresso do trabalho real; reaproveitamento e preparação da comparação têm fases próprias. A quarta etapa Exportar mostra o resumo do lote, revalida a revisão e pede o destino do ZIP.

O pacote contém um PNG sem perdas por tela e a planilha consolidada Tags.xlsx. A cópia JPG de qualidade 100 é opcional. O perfil padrão de 3072 × 1806 px pode ser alterado em Ajustes do lote. O encaixe preserva as proporções. O PNG usa os mesmos pixels da prévia. A exportação do inventário de edição em CSV, XLSX ou JSON é independente da planilha de tags.

Sessões antigas revalidam análises e migram decisões conflitantes para a política automática. Inventários schema 2 usam UID e revisão; schema 1 precisa ser reexportado para edição. A antiga segmentação opcional permanece retirada. O v12 é automático e incorporado ao executável, com cache de inferência separado do OCR e a mesma proteção na prévia e na exportação. Modelos Paddle e ONNX Runtime continuam no pacote.

## Política operacional atual

A limpeza retira leituras numéricas confirmadas e as indicações dinâmicas M, M*, SBY e DTY. As caixas **MOS, ASUO e MSUO** conservam a sigla e a moldura completa, inclusive a borda superior. A limpeza retira o realce de ativação e a contagem regressiva. A regra vale também para as sessões antigas. Um campo sem dados no fundo do PI Vision não permite deduzir o estado elétrico do equipamento.

O programa retira **L, LL, H e HH** quando a posição junto ao visor, a tag, a leitura, a moldura e o símbolo de prioridade confirmam uma indicação de alarme ativo. As mesmas letras permanecem em limites fixos, legendas e unidades. A retirada de uma leitura composta exige que o programa consiga separar o número da unidade. Tags, textos de engenharia, contornos e regiões protegidas têm prioridade.

Preenchimentos escuros comprovados de níveis, válvulas, atuadores e campos circulares passam a claros. Textos, unidades, contornos e graduações são preservados. Na revisão, escolha **Manter na imagem** ou **Remover da imagem** quando a ação estiver disponível. Passe o ponteiro sobre botões, ícones e campos para consultar a ajuda.

## Histórico de validação de versões anteriores

O aceite da política automática e da interface de quatro etapas do pipeline 17 é identificado pela execução de CI que gera os pacotes. As notas da versão registram a fonte, os resultados e os hashes da distribuição. Os resultados históricos abaixo não substituem o aceite dessa mudança de produto. O renderer literal de referência continua disponível internamente para testes e comparações de fidelidade.

O Help foi substituído por um guia completo em português e inglês, incorporado dos mesmos arquivos Markdown do pacote. São 13 assuntos com índice adaptável, busca sem distinção de acentos, comandos de exemplo, solução de problemas e atalhos F1/Esc/Ctrl+F. As instruções distinguem a planilha Tags.xlsx do inventário editável e explicam seus campos de consulta. Os testes cobrem os dois idiomas e os 13 assuntos em duas dimensões de janela; a inspeção visual usa o executável portátil.

A rodada 4.1.4 acrescentou regressões para alertas quadrados junto a válvulas, R/U/T/O vazados, ponteiro de nível achatado, preenchimentos cinza de válvulas, BAD, limites L/LL/H/HH e franjas numéricas. Essa rodada validou limites confirmados selecionados. Uma revisão posterior passou a preservar todas as marcações L/LL/H/HH. Esses testes históricos descrevem a política de cada rodada. Consulte o [registro das correções gráficas](CORRECOES_GRAFICAS_4.1.4.md).

A suíte completa da base anterior à revisão final passou com **322 testes Rust**, **1 teste CLI** e **17 testes Python**, sem falhas. Os 14 testes Rust ignorados requerem execução explícita com assets, fixtures locais ou diagnóstico e não são contados nesses 322. A aceitação de preparação com OCR real foi executada separadamente e passou, verificando reaproveitamento e igualdade entre prévia e PNG exportado. `cargo fmt --all -- --check`, Clippy com `-D warnings` e a checagem de neutralidade passaram. A base de dependências não mudou; o CI mantém audit e deny com sua própria base atualizada. A [auditoria de ruídos](AUDITORIA_RUIDOS_4.1.4.md) registra 14 achados corrigidos e a verificação independente dos patches.

A rodada anterior também verificou as escolhas por ocorrência de MOS e alarmes, posteriormente substituídas pela política automática do pipeline 17. Esses testes históricos não descrevem os controles atuais. O executável portátil passou na aceitação offline e em 20 cenários de interface, sem erros nem gravação de preferências. A integridade do ZIP e a presença dos scripts de desbloqueio foram verificadas.

As cinco referências reais locais passaram no QA final, com zero regiões numéricas ou dinâmicas residuais detectadas e zero danos nas proteções e arestas verificadas. A conferência independente passou em 48 verificações de pixels, incluindo 90 unidades e 16 selos avaliados nos critérios de preservação, os contornos de válvulas e níveis, os resíduos específicos e os 268 pixels da linha tracejada junto ao horário. A moldura e o corpo de MSUO ficaram integralmente no fundo esperado, e os 2.691 pixels da moldura vizinha permaneceram íntegros até sua limpeza. Isso valida essas amostras; não certifica documentos não examinados nem elimina os limites dos classificadores. Os documentos e suas capturas permanecem fora do Git.

No aceite anterior à política automática, seis retomadas de sessões com Manter/Pendente passaram no QA, preservando UID, decisão e pixels do valor/unidade, do modo `M*` completo e do antigo Label `MSU` recuperado como `MSUO`. Os testes também conferem a moldura ciano e a ausência de classificações concorrentes.

As regressões cobrem identidade, origem, decisões pendentes, geometria rotacionada, cache, fila, importação raster/TIFF, inspeção e CSV seguro. O pacote é testado com PNG idêntico à prévia, JPG de qualidade 100 e Excel com texto literal e coordenadas finais. Os ensaios gráficos incluem indicadores de nível vazios, contornos cinza de bombas, PSD, proteção manual e recuperação de percentuais junto a válvulas. Na referência local, os nove percentuais foram confirmados, incluindo os dois que escapavam da análise anterior. Isso não certifica telas não examinadas.

MSI e Setup passam a criar atalho na área de trabalho do usuário, além do Menu Iniciar. A geração WiX e a validação ICE de um pacote sintético passaram; os avisos ICE91 correspondem à instalação deliberadamente restrita ao usuário atual. O CI exercita instalação, destino dos atalhos, reparo após exclusão do atalho e remoção nas duas rotas, numa máquina descartável. O teste não instala nem desinstala o app na máquina do operador.

## Distribuição e limites

A distribuição [4.1.11](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v4.1.11) inclui o ZIP portátil, o MSI e o Setup EXE para Windows x64. Confira os arquivos com o SHA-256 antes de instalar.

O [fluxo local de distribuição](RELEASE_LOCAL_WINDOWS.md) descreve as verificações do portátil e dos instaladores. Os critérios de inspeção orientam a revisão de engenharia. A cobertura de OCR depende das referências disponíveis, e uma amostra parcial limita as conclusões às ocorrências verificadas. Os documentos privados ficam fora da distribuição.
