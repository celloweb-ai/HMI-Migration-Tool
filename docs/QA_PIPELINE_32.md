# Conferência das sinóticas no pipeline 32

Uma tela com avisos pode ser exportada. O relatório mantém os motivos e as posições que precisam de conferência. A opção de exportar continua sujeita à disponibilidade do arquivo, a um recorte válido e à consistência da sessão.

## Como interpretar os resultados

| Verificação | O que mede |
| --- | --- |
| QA de imagem | Tinta e cores residuais, preservação dos elementos protegidos, continuidade de linhas e demais regras do desenho |
| Texto na posição | Palavra exata em uma ocorrência localizada automaticamente no recorte |
| Item confirmado | Uma correspondência única com texto, posição, classe e ação corretos |
| Inspeção com referência | QA de imagem aprovado, nenhuma revisão regional pendente e todos os itens da referência confirmados |
| Normalização verificada | Inspeção aprovada com inventário integral, sem remoções inesperadas |

A amostra do pacote tem 100 telas. Há quatro inventários integrais de referência e 96 parciais. As páginas integrais são Marine 20, Marine 72, Topside 162 e Vendor 71. A lista de 438 itens para comparação histórica cresceu para 536 ao ampliar três dessas páginas. Uma leitura localizada com a posição fornecida é útil para diagnosticar um erro de detecção. Ela fica fora do resultado de localização automática.

## Regras desta versão

- A sessão passa à versão 32. O cache do detector v30 continua válido para os mesmos pixels e modelos. As verificações de contexto e as releituras locais rodam também quando a detecção vem do cache. A aplicação mantém as escolhas manuais ao reconciliar a análise.
- O G18 AB1 identifica SI como intertravamento de segurança na página 106. A página 109 relaciona BAD à moldura magenta de uma leitura inválida. Um SI na coluna de alarmes junto ao controlador e aos limites é preservado. Uma letra em caixa ligada à tubulação é diferenciada de uma indicação de modo por suas paredes, conexões e fundo.
- O reconhecedor procura o interior de selos claros junto às válvulas. Antes de associar um percentual à posição da válvula, relê o valor e exige a tag completa. As páginas 187 e 188 do G18 mostram MSUO e ASUO junto ao temporizador. As páginas 250 a 252 distinguem MOS e as duas indicações de partida. Em placas de partida com pouca definição, a posição dos outros instrumentos orienta uma leitura local com duas preparações da imagem. As respostas de referência e o número da página ficam fora dessa etapa.
- Em campos invertidos, a verificação cobre a placa fechada inteira, inclusive os espaços internos dos algarismos. Uma superfície clara só é aceita como fundo convertido quando as duas bordas horizontais comprovam o mesmo tom. A correção automática exige uma leitura numérica confirmada e autorização de remoção.
- Conforme a seção 3 do plano de remediação, uma anotação de pressão de abertura de válvula de segurança é uma referência fixa de engenharia. A exceção a `SET @` requer uma linha alinhada de prefixo, número e unidade de pressão, uma única tag PSV completa logo abaixo e leituras confiáveis. O número fica como rótulo, sem vínculo de PV. O tratamento de ajustes de controladores permanece separado. A unidade minúscula m após a leitura de nível requer a posição do valor e a identificação de nível ou a legenda de calado acima.
- Nas caixas SBY e DTY, a tinta é removida dentro do rebaixo. Nos indicadores em grade, um quadrado interno fechado e três lados externos identificam o contorno quando a grade coincide com a quarta borda. Os pixels protegidos continuam preservados.
- Os temporizadores são relidos como um campo único. Se o traço vertical atravessa um algarismo, a reconstrução exige continuidade de ambos os lados. O QA verifica a linha e a superfície limpa.
- O relatório de cor considera a imagem antes de aplicar a paleta cinza e redimensionar. A continuidade do topo das caixas MOS é medida no PNG final.

## Repetir a amostra

Na pasta do pacote de QA, use a sessão em branco `revisao-100.pivision` para partir dos PDFs. O script `repetir.py` valida os arquivos e grava resultados em uma pasta nova. Para repetir uma tela, acrescente `--tela marine38`. A validação do próprio aplicativo mantém o código de retorno 1 para uma inspeção com pendências.

```sh
python repetir.py caminho/hmi-migration-tool.exe Documentos resultados
```

## Conferência externa reproduzível

As ferramentas em `tools` funcionam fora do aplicativo. Elas não gravam decisões nas telas. Use Python 3.11 ou mais recente com PyMuPDF e Pillow e instale Tesseract 5 com o idioma inglês para as leituras auxiliares. Os PDFs permanecem na pasta local de documentos. O conjunto de evidências contém `fontes.json`, `revisao-100.pivision`, `evidencias/triagem.json` e as referências. Os comandos abaixo partem da raiz do código, com esses arquivos em `qa32` e os PDFs em `Documentos`.

### 1. Extrair as três listas de engenharia

```sh
python tools/qa_mi20.py Documentos/lista-instrumentos.pdf dados/mi20 --sha256 $sha256_mi20
python tools/qa_j27.py Documentos/lista-io.pdf dados/j27 --sha256 $sha256_j27
python tools/qa_topsides.py Documentos/lista-malhas.pdf dados/topsides --mi20 dados/mi20/tags.csv --j27 dados/j27/tags.csv --sha256 $sha256_topsides
```

Os extratores leem as colunas dos PDFs com camada de texto. Antes de executar os exemplos, configure cada variável com o SHA-256 aprovado para a respectiva revisão AB. Os extratores verificam o hash antes de aplicar a geometria das tabelas. A saída identifica documento, página, linha e papel da tag. Entradas fora da gramática de identificadores vão para `revisar.csv`. Uma nova revisão requer conferência dos cabeçalhos e das colunas antes da atualização do resumo criptográfico.

### 2. Fazer a leitura independente

```sh
python tools/qa_inventory.py qa32/fontes.json qa32/evidencias/triagem.json Documentos dados/triagem --tags dados/topsides/catalogo.csv --workers 2
```

A leitura usa o recorte cadastrado de cada página candidata, em tons de cinza, com segmentação de texto esparso. O catálogo é consultado depois da inferência. Uma página sem palavras ou com falha aparece na triagem. A ferramenta reaproveita leituras com mesma identidade de documento, página, geometria e versões. Uma ocorrência ausente das listas pode ser um elemento gráfico, um equipamento de pacote ou uma leitura incorreta.

### 3. Executar o aplicativo e confrontar as leituras

```sh
python tools/qa_batch.py caminho/hmi-migration-tool.exe qa32 Documentos dados/teste --tela marine20 --tela topside65
python tools/qa_batch.py caminho/hmi-migration-tool.exe qa32 Documentos dados/completo --todas --workers 2
python tools/qa_reconcile.py dados/topsides/catalogo.csv dados/triagem dados/cruzamento --inspecoes dados/completo
python tools/qa_reference_check.py dados/completo qa32/referencias dados/leituras-locais.csv
```

Use `--todas` somente quando houver espaço para os arquivos de inspeção nativos. O lote mantém a execução das páginas seguintes ao encontrar um aviso. O código de saída 0 indica que as inspeções executadas passaram, 1 indica pendência e 2 indica falha de execução. O manifesto liga cada resultado ao executável, PDF, configuração e referência. Para reavaliar com novos arquivos ou modelos, use uma nova pasta de saída.

O cruzamento registra a leitura de cada tag e as fontes onde aparece. A dupla concordância requer sobreposição de pelo menos metade da menor área e texto coincidente. Ela ajuda a priorizar a revisão. A ferramenta de recortes valida o SHA-256 dos pixels e roda duas configurações do Tesseract, sem fornecer a palavra esperada ao reconhecedor. Dois resultados do mesmo motor contam como duas leituras de apoio.

### 4. Reler áreas sem mostrar as respostas ao leitor

O utilitário opcional usa os dois arquivos de reconhecimento existentes na pasta de modelos do aplicativo. Para esse passo instale NumPy, OpenCV, ONNX Runtime para CPU e Pillow no ambiente Python. Ele verifica os arquivos do modelo e do dicionário por SHA-256. Use pastas novas para cada execução.

```sh
python tools/qa_fields.py separar qa32/referencias dados/areas
python tools/qa_fields.py ler dados/areas dados/completo caminho/models dados/leituras
python tools/qa_fields.py conferir qa32/referencias dados/leituras dados/comparacao.csv
```

O primeiro comando separa página, dimensões, resumo dos pixels e coordenadas. O segundo recebe apenas essas áreas e a análise automática da tela. Quando há uma única ocorrência na posição, conserva seu texto. Em caso de ausência ou sobreposição, lê a área em três variantes, incluindo duas que separam o interior da moldura. A proposta requer ao menos duas leituras iguais com confiança de 0,90 ou mais. Variantes do mesmo modelo são correlacionadas. O terceiro comando compara os resultados gravados com as respostas exatas, inclusive maiúsculas, pontuação e espaços internos.

A opção `--segunda-leitura` do comando `ler` também verifica cada leitura isolada. Ao detectar conflito entre a ocorrência original e duas variantes com confiança de pelo menos 0,95, consulta o Tesseract em duas preparações e dois modos de segmentação. A sugestão alternativa exige apoio de pelo menos duas leituras sem empate, incluindo uma com confiança mínima de 80 e duas leituras locais concordantes. O utilitário conserva o texto original se a alternativa encurtar a ocorrência. Quando não há candidato e a área excede a proporção do reconhecedor de 320 × 48, uma transcrição de linha extensa exige concordância entre dois modos com confiança média de pelo menos 90 em cada um. O registro guarda as alternativas. Os modos de um mesmo motor são correlacionados.

```sh
python tools/qa_fields.py ler dados/areas dados/completo caminho/models dados/leituras-cruzadas --segunda-leitura
python tools/qa_fields.py conferir qa32/referencias dados/leituras-cruzadas dados/comparacao-cruzada.csv
```

Esse ensaio mede transcrição em áreas delimitadas. Não valida a localização sem ajuda, a classe ou a ação. Ele não altera a imagem, o relatório de inspeção nem o estado de aprovação. Para conferir outra amostra, forneça seu próprio conjunto de referências e a pasta com as respectivas inspeções.

### 5. Consolidar fragmentos de tags sobrepostas

```sh
python tools/qa_consolidate.py dados/topsides/catalogo.csv dados/triagem dados/completo dados/propostas --lote
```

A ferramenta exige uma leitura curta contida em uma tag completa da própria análise, com o mesmo prefixo, mais uma leitura auxiliar de alta confiança e duas listas de engenharia que atribuam o mesmo papel à tag completa. A forma curta não pode constar no catálogo. Ela preserva repetições em outras posições e rejeita sessões já editadas, vínculos manuais, alterações de recorte e revisões divergentes. O JSON de cada proposta relaciona os identificadores e as linhas dos documentos. A sessão proposta descarta apenas o registro sobreposto. Não há comando para apagar pixels ou aprovar a tela.

Com `--lote`, o arquivo `lote-para-revisao.pivision` reúne as páginas inspecionadas, com as propostas já incorporadas e sem aprovação de exportação. Abra a sessão no mesmo ambiente que gerou as inspeções, confira a prévia e valide o lote. Mudar o aplicativo de pasta, os modelos, o caminho ou a versão da fonte pode disparar uma nova análise automática. Nesse caso, repita o cruzamento no ambiente de uso para não perder a consolidação.

## Critérios de engenharia

- O G18-0007-001 AB1 orienta a análise de campos e modos nas páginas 114, 132 e 137, inibições nas páginas 187 a 192, válvulas nas páginas 194 a 210 e estações na página 263.
- As listas de engenharia vinculam o ponto físico, a malha e a função. Use o identificador de cada ocorrência e confira sua associação nas listas de I/O, de instrumentos e de funções.
- A indicação de faixa da lista de alarmes e a calibração das listas de I/O podem ter bases diferentes. A ferramenta mantém os registros separados. Não transfere limites, faixas ou estados ativos para as telas.
- Para confirmar a cobertura integral a partir dos J25, inventarie cada ocorrência no recorte original, inclusive repetições, unidades, estados e legendas. Revise ambiguidades e confira a fidelidade visual dos símbolos, conexões e bordas. Consulte [Cobertura do OCR](COBERTURA_OCR.md) e [Revisão e exportação](REVISAO_E_EXPORTACAO.md).
