# HMI Migration Tool 4.1.6

A versão reúne as correções de fidelidade do pipeline 24 e reconhecimento v22 com a revisão guiada em quatro etapas. O modelo v12 continua incorporado, com os mesmos pesos; esta atualização não inclui retreinamento.

## Alterações

- Recuperação de leituras curtas, unidades adjuntas, percentuais assinados e compostos com comandos A/M, exigindo confirmação por dois caminhos de OCR.
- Limpeza de resíduos numéricos, modos, marcadores inválidos, tabelas de limites e controles superiores comprovados. Unidades, alarmes L/LL/H/HH, identificadores e contornos continuam preservados.
- Correção de células A/R, placas MOS/UCP/LCP, preenchimentos e molduras, conservando os glifos da origem. Saída em branco, preto e tons de cinza.
- QA com referência na origem, cobertura ampliada de contornos, localização de pendências e indicação dos limites de auditoria. Falhas reais continuam bloqueando a exportação.
- Revisão orientada à próxima ação, pendências da tela atual, navegação anterior/próxima, destaque na original, lateral recolhível e ajuda por teclado, clique e hover.
- OCR com progresso real e sem círculo animado; exportação com resumo responsivo e uma única ação para salvar o ZIP.

## Conteúdo e instalação

A distribuição Windows x64 contém ZIP portátil, MSI e Setup EXE. O aplicativo exporta PNG sem perdas e JPG de qualidade 100 por tela, em 3072 × 1806 px, e Tags.xlsx com leituras originais, unidades associadas e coordenadas.

Use uma das rotas de instalação. O portátil deve ser extraído integralmente; modelos e DLLs permanecem junto ao executável. Consulte o [manual rápido](../LEIA-ME.md). MSI e EXE conservam os atalhos por usuário na Área de Trabalho e no menu Iniciar.

Os arquivos da distribuição são produzidos pelo CI Windows e acompanhados de checksums, inventário dos instaladores e relatório dos testes de instalação. O manifesto de publicação associa commit, execução de CI e hashes. GitHub, distribuição local e Google Drive recebem os mesmos arquivos verificados.

## Validação e limites

Antes da promoção de versão, passaram 525 testes unitários e um CLI, 17 testes Python, dez telas da amostra corrigida e cinco referências adicionais com OCR e exportação reais. Passaram 407 oráculos na amostra e treze em três referências adicionais; onze controles negativos e três positivos verificaram as proteções. Os dez PNGs dos ZIPs conferiram pixel a pixel com as prévias.

A promoção altera a identificação da aplicação e a documentação. O CI executa novamente os checks e valida o portátil, os dois instaladores, seus payloads, atalhos e desinstalação em ambiente isolado. Os resultados dessa execução acompanham a release; consulte também os [detalhes da validação local](CORRECOES_REVISAO_E_FIDELIDADE.md).

OCR e modelo treinado foram exercitados em CPU. GPU/DirectML, Narrador e tarefas com operadores não foram certificados nesta rodada. Documentos de cliente, imagens de avaliação, sessões e checkpoints privados permanecem fora dos pacotes e do Git.
