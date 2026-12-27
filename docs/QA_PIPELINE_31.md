# Validação das sinóticas no pipeline 31

O aplicativo permite exportar as telas com avisos de QA. A certificação continua separada da exportação. Para uma tela ter `normalization_verified=true`, a inspeção deve passar com um inventário integral, correspondências unívocas e nenhuma remoção imprevista. Uma amostra parcial ou a ausência de referência deixa a cobertura integral sem comprovação.

## O que mudou

- A sessão usa a versão 31. O detector e a fusão originais mantêm a identificação v30 para reutilizar leituras por conteúdo, versão dos modelos e geometria. O aplicativo repete as novas verificações locais mesmo quando a leitura está em cache. Decisões manuais são reaplicadas depois.
- As verificações locais distinguem posições de válvula de unidades de engenharia, separam sufixos pela tinta do campo, localizam tags em notas e conferem duplicações por posição. Um rótulo de erro ao lado do instrumento precisa de geometria compatível e nova leitura. A ocorrência preservada de um comando tem prioridade sobre a interpretação automática.
- O preenchimento exige evidência de que todas as áreas já neutralizadas foram tratadas por completo ou de que a região representa uma estrutura estática. Um preenchimento fora da janela do modelo que não satisfaz esses critérios permanece sinalizado.
- A recuperação de um cruzamento curto exige tinta contínua na fonte, traços laterais alinhados, contraste com o fundo e ausência de proteção. A verificação final procura trechos que ainda estejam interrompidos.
- Em placas MOS comprimidas, o contorno depende de evidência das duas paredes, do topo, da base e do texto. A verificação visual da entrega usa a imagem reduzida no tamanho de saída.
- A auditoria das páginas densas dimensiona a reserva de pontos conforme a resolução, com tetos de 800 mil pontos para validação de campos e 262.144 sementes de cor. Esgotar uma reserva continua gerando pendência.

## Conferência externa reproduzível

As ferramentas em `tools` funcionam fora do aplicativo. Elas não gravam decisões nas telas. Use Python 3.11 ou mais recente com PyMuPDF e Pillow e instale Tesseract 5 com o idioma inglês para as leituras auxiliares. Os PDFs permanecem na pasta local de documentos. O conjunto de evidências contém `fontes.json`, `revisao-85.pivision`, `evidencias/triagem.json` e as referências. Os comandos abaixo partem da raiz do código, com esses arquivos em `qa31` e os PDFs em `Documentos`.

### 1. Extrair as três listas de engenharia

```sh
python tools/qa_mi20.py Documentos/lista-instrumentos.pdf dados/mi20 --sha256 $sha256_mi20
python tools/qa_j27.py Documentos/lista-io.pdf dados/j27 --sha256 $sha256_j27
python tools/qa_topsides.py Documentos/lista-malhas.pdf dados/topsides --mi20 dados/mi20/tags.csv --j27 dados/j27/tags.csv --sha256 $sha256_topsides
```

Os extratores leem as colunas dos PDFs com camada de texto. Antes de executar os exemplos, configure cada variável com o SHA-256 aprovado para a respectiva revisão AB. Os extratores verificam o hash antes de aplicar a geometria das tabelas. A saída identifica documento, página, linha e papel da tag. Entradas fora da gramática de identificadores vão para `revisar.csv`. Uma nova revisão requer conferência dos cabeçalhos e das colunas antes da atualização do resumo criptográfico.

### 2. Fazer a leitura independente

```sh
python tools/qa_inventory.py qa31/fontes.json qa31/evidencias/triagem.json Documentos dados/triagem --tags dados/topsides/catalogo.csv --workers 2
```

A leitura usa o recorte cadastrado de cada página candidata, em tons de cinza, com segmentação de texto esparso. O catálogo é consultado depois da inferência. Uma página sem palavras ou com falha aparece na triagem. A ferramenta reaproveita leituras com mesma identidade de documento, página, geometria e versões. Uma ocorrência ausente das listas pode ser um elemento gráfico, um equipamento de pacote ou uma leitura incorreta.

### 3. Executar o aplicativo e confrontar as leituras

```sh
python tools/qa_batch.py caminho/hmi-migration-tool.exe qa31 Documentos dados/teste --tela marine20 --tela topside65
python tools/qa_batch.py caminho/hmi-migration-tool.exe qa31 Documentos dados/completo --todas --workers 2
python tools/qa_reconcile.py dados/topsides/catalogo.csv dados/triagem dados/cruzamento --inspecoes dados/completo
python tools/qa_reference_check.py dados/completo qa31/referencias dados/leituras-locais.csv
```

Use `--todas` somente quando houver espaço para os arquivos de inspeção nativos. O lote mantém a execução das páginas seguintes ao encontrar um aviso. O código de saída 0 indica que as inspeções executadas passaram, 1 indica pendência e 2 indica falha de execução. O manifesto liga cada resultado ao executável, PDF, configuração e referência. Para reavaliar com novos arquivos ou modelos, use uma nova pasta de saída.

O cruzamento registra a leitura de cada tag e as fontes onde aparece. A dupla concordância requer sobreposição de pelo menos metade da menor área e texto coincidente. Ela ajuda a priorizar a revisão. A ferramenta de recortes valida o SHA-256 dos pixels e roda duas configurações do Tesseract, sem fornecer a palavra esperada ao reconhecedor. Dois resultados do mesmo motor contam como duas leituras de apoio.

## Critérios de engenharia

- O G18-0007-001 AB1 orienta a análise de campos e modos nas páginas 114, 132 e 137, inibições nas páginas 187 a 192, válvulas nas páginas 194 a 210 e estações na página 263.
- As listas de engenharia vinculam o ponto físico, a malha e a função. Use o identificador de cada ocorrência e confira sua associação nas listas de I/O, de instrumentos e de funções.
- A indicação de faixa da lista de alarmes e a calibração das listas de I/O podem ter bases diferentes. A ferramenta mantém os registros separados. Não transfere limites, faixas ou estados ativos para as telas.
- Para confirmar a cobertura integral a partir dos J25, inventarie cada ocorrência no recorte original, inclusive repetições, unidades, estados e legendas. Revise ambiguidades e confira a fidelidade visual dos símbolos, conexões e bordas. Consulte [Cobertura do OCR](COBERTURA_OCR.md) e [Revisão e exportação](REVISAO_E_EXPORTACAO.md).

### 4. Reler áreas sem mostrar as respostas ao leitor

O utilitário opcional usa os dois arquivos de reconhecimento existentes na pasta de modelos do aplicativo. Para esse passo instale NumPy, OpenCV, ONNX Runtime para CPU e Pillow no ambiente Python. Ele verifica os arquivos do modelo e do dicionário por SHA-256. Use pastas novas para cada execução.

```sh
python tools/qa_fields.py separar qa31/referencias dados/areas
python tools/qa_fields.py ler dados/areas dados/completo caminho/models dados/leituras
python tools/qa_fields.py conferir qa31/referencias dados/leituras dados/comparacao.csv
```

O primeiro comando separa página, dimensões, resumo dos pixels e coordenadas. O segundo recebe apenas essas áreas e a análise automática da tela. Quando há uma única ocorrência na posição, conserva seu texto. Em caso de ausência ou sobreposição, lê a área em três variantes, incluindo duas que separam o interior da moldura. A proposta requer ao menos duas leituras iguais com confiança de 0,90 ou mais. Variantes do mesmo modelo são correlacionadas. O terceiro comando compara os resultados gravados com as respostas exatas, inclusive maiúsculas, pontuação e espaços internos.

Esse ensaio mede transcrição em áreas delimitadas. Não valida a localização sem ajuda, a classe ou a ação. Ele não altera a imagem, o relatório de inspeção nem o estado de aprovação. Para conferir outra amostra, forneça seu próprio conjunto de referências e a pasta com as respectivas inspeções.

### 5. Consolidar fragmentos de tags sobrepostas

```sh
python tools/qa_consolidate.py dados/topsides/catalogo.csv dados/triagem dados/completo dados/propostas --lote
```

A ferramenta exige uma leitura curta contida em uma tag completa da própria análise, com o mesmo prefixo, mais uma leitura auxiliar de alta confiança e duas listas de engenharia que atribuam o mesmo papel à tag completa. A forma curta não pode constar no catálogo. Ela preserva repetições em outras posições e rejeita sessões já editadas, vínculos manuais, alterações de recorte e revisões divergentes. O JSON de cada proposta relaciona os identificadores e as linhas dos documentos. A sessão proposta descarta apenas o registro sobreposto. Não há comando para apagar pixels ou aprovar a tela.

Com `--lote`, o arquivo `lote-para-revisao.pivision` reúne as páginas inspecionadas, com as propostas já incorporadas e sem aprovação de exportação. Abra a sessão no mesmo ambiente que gerou as inspeções, confira a prévia e valide o lote. Mudar o aplicativo de pasta, os modelos, o caminho ou a versão da fonte pode disparar uma nova análise automática. Nesse caso, repita o cruzamento no ambiente de uso para não perder a consolidação.
