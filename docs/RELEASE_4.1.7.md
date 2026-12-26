# HMI Migration Tool 4.1.7

Esta versão reúne as correções de resíduos do pipeline 25 e OCR v23, uniformiza placas e letras de comando e simplifica a entrada na revisão. O modelo v12 permanece incorporado com os mesmos pesos.

## Alterações

- Retirada de prefixos numéricos residuais, leituras em campos invertidos, valores após `SET @` e números de tabelas de nível, preservando unidades, siglas, tags, grades e contornos.
- Tratamento de estados digitais confirmados, seleções de equipamento, `BAD` e exclamações de alarme. Legendas estáticas, MOS e alarmes L/LL/H/HH continuam preservados.
- PSD, ESD e HIPPS com identificação preta sobre cinza claro; comandos A/R/U/O em quadrados individuais com borda preta, fundo claro e glifos reais da origem. Preservação de pares L/U e padronização de quadrados de diagnóstico.
- QA ampliado para detectar números parcialmente retirados, fragmentos de status e interferência nas unidades. Falhas de qualidade continuam bloqueando a exportação.
- Etapa Revisar inicia com a lateral recolhida e visualização em Dois painéis. Guia bilíngue corrigido; preferência Reduzir movimento retirada; cache em Armazenamento local, separado da explicação de privacidade.
- Revalidação automática das análises antigas pelo pipeline 25 e OCR v23.

## Conteúdo e instalação

A distribuição Windows x64 contém ZIP portátil, MSI e Setup EXE. Use uma das rotas de instalação. Extraia o portátil integralmente e mantenha modelos e DLLs junto ao executável. MSI e Setup instalam por usuário, com atalhos na Área de Trabalho e no menu Iniciar. Consulte o [manual rápido](../LEIA-ME.md).

A exportação do app contém PNG sem perdas e JPG de qualidade 100 por tela em 3072 × 1806 px, além de `Tags.xlsx` com leituras originais, unidades e coordenadas. Retirar uma leitura da imagem não a retira do inventário OCR associado à tag.

Os três pacotes são compilados do mesmo commit e acompanhados de checksums e inventário dos instaladores. O manifesto da distribuição identifica a origem da compilação, os testes efetivamente executados e os hashes. GitHub, pasta local e Google Drive recebem os mesmos bytes verificados; as versões anteriores são preservadas.

## Validação e limites

Antes da promoção, passaram 551 testes unitários, um CLI, 17 regressões Python, autoteste do executável e dez telas dirigidas com OCR, conversão e exportação reais. As dez exportações contêm PNG idêntico à prévia, JPG e Excel de quatorze colunas, totalizando 391 registros de tags por ocorrência de tela. As verificações adicionais conferem resíduos, unidades completas, glifos e contornos contra máscaras anotadas na origem.

A amostra inclui Vendor packages 75, 76, 602, 603 e 604 e Topside 117, 118, 120, 160 e 161. Trata-se de regressão dirigida pelos problemas relatados, não de novo sorteio, treinamento ou avaliação de telas inéditas. Consulte o [registro completo de implementação e validação](CORRECOES_OCR_SETPOINTS_E_REVISAO.md).

A promoção altera a identificação e a documentação. A execução do CI desta versão foi impedida antes do primeiro passo por cobrança ou limite de gastos da conta GitHub. A distribuição é compilada localmente com Rust 1.99.1 para Windows x64, sem modificar as configurações financeiras da conta.

A aceitação local verifica a suíte Rust, as regressões Python, o executável portátil, os arquivos empacotados, os payloads extraídos de MSI e EXE e a validação estrutural do MSI. Em 26/12/2026, os mesmos binários publicados também concluíram instalação, reparo e desinstalação em Windows Sandbox, pelas duas rotas, MSI e Setup EXE, sem GitHub Actions. Os 739 arquivos foram conferidos antes e depois do reparo, com quatro autotestes e limpeza dos atalhos e dos registros de instalação. Os atestados suplementares identificam a execução `4b3b670c69234e878c25434157211601`; os relatórios originais continuam preservados como registro da publicação. Veja o [fluxo local e os critérios de validação](RELEASE_LOCAL_WINDOWS.md).

Os ensaios de OCR e modelo foram executados em CPU. GPU/DirectML, Narrador e estudos com operadores não foram certificados nesta rodada. PDFs, imagens, anotações, sessões e checkpoints privados permanecem fora do Git e dos pacotes.
