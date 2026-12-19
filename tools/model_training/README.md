# Experimento local de segmentação visual

Ferramentas para anotar telas de referência, treinar uma saída de preenchimento
neutro e comparar a candidata com o render real do aplicativo. Este diretório não
é carregado pelo app, pelo instalador ou pelo empacotador. Não treina o OCR.

O modelo original mantém suas sete classes e seus pesos. Uma cabeça adicional de
4.497 parâmetros recebe RGB e as características originais de refinamento. A
saída `fill_probs` distingue superfícies cinza de equipamentos/seletores de
contornos, textos, unidades, setas e símbolos estáticos. Um treinamento desta
cabeça não demonstra melhoria das sete classes originais.

## Dados e revisão

Use uma configuração **privada** em `.dev/`, com os caminhos dos PDFs, as páginas
selecionadas e os nomes dos membros ONNX/JSON do ZIP original. `prepare.py` extrai
o raster dominante de cada página e registra hashes, dimensões, origem e split.
O documento de teste não pode contribuir para treino/validação. Agrupe variações
da mesma família no mesmo split e execute `split_audit.py` antes do treinamento.

`propose.py` sugere componentes neutros **a partir da origem**. Cada sugestão
precisa de uma decisão explícita e visualmente revisada: `fill`, `preserve` ou
`skip`, com motivo e revisor. A previsão de um modelo ou a conversão do app não
serve como rótulo. `annotate.py` rejeita propostas/origens alteradas e decisões
ausentes. Valores das máscaras: `1` preencher, `0` preservar e `255` não anotado.
A ausência de anotação não significa fundo nem autoriza remoção.

Decisões `fill` exigem `preserve_component_rim: true`. A máscara preserva o
contorno de um pixel do componente, inclusive ao redor de vazios internos.
Isso impede que a própria métrica premie apagar a moldura cinza de um seletor.

O experimento inicial usa anotações revisadas pelo assistente. São anotações
parciais, sem adjudicação independente por especialista de operação. A métrica
nas regiões anotadas não certifica todos os pixels das telas nem o acervo inteiro.

## Execução

São ferramentas de pesquisa opcionais, com ambientes Python separados do app.
O ambiente de treinamento precisa de PyTorch, ONNX, NumPy, Pillow, OpenCV e
PyMuPDF. O executável Python de inferência precisa de NumPy e ONNX Runtime CPU
1.23.0, compatível com o contrato API 23 adotado pelo app. Os relatórios registram
as versões realmente usadas. Não altere dependências de execução do aplicativo.

```powershell
# $trainPython e $ortPython são os executáveis dos ambientes locais.
& $trainPython tools/model_training/prepare.py .dev/experimento/config.json .dev/experimento/data
& $trainPython tools/model_training/propose.py .dev/experimento/data
# Revisar as pranchas e gravar source-review.json com cada decisão.
& $trainPython tools/model_training/annotate.py .dev/experimento/data .dev/experimento/data/source-review.json
& $trainPython tools/model_training/split_audit.py .dev/experimento/data
& $trainPython tools/model_training/parity.py .dev/experimento/data $ortPython
& $trainPython tools/model_training/train.py .dev/experimento/data .dev/experimento/run-01 --epochs 60
& $trainPython tools/model_training/verify_export.py .dev/experimento/data .dev/experimento/run-01 $ortPython
```

O treino lê rótulos somente de treino/validação. Escolhe o checkpoint por F2 de
validação com penalização de regiões negativas tocadas, em limiar fixo de 0,95.
Preserva os pesos originais, registra a semente e exporta sem reescrever o grafo
original. `verify_export.py` usa outro processo/ambiente para verificar paridade
ONNX Runtime/PyTorch e ausência de mudança da saída semântica original.

## Comparação da conversão

O teste Rust ignorado `export_model_comparison_baseline` usa o OCR real e o mesmo
`prepare_canvas`/render do produto. Não carrega a candidata. Execute com o
toolchain MSVC do CI e os assets locais existentes:

```powershell
$env:HMI_MODEL_BENCHMARK_ROOT = (Resolve-Path .dev/experimento/data).Path
$env:HMI_MIGRATION_FORCE_CPU = '1'
cargo +1.99.1-x86_64-pc-windows-msvc test --locked export_model_comparison_baseline -- --ignored --nocapture --test-threads=1
& $trainPython tools/model_training/compare.py .dev/experimento/data .dev/experimento/run-01 $ortPython --split validation
```

`compare.py` faz inferência nos componentes elegíveis da entrada preparada inteira,
sem limitar a previsão às regiões anotadas. O critério de aplicação é confiança
média do núcleo sólido >= 0,95. A região conectada deve ser neutra e estar nos
limites geométricos conservadores documentados no código. Proteções de texto,
unidades e intervenções manuais do app vetam o componente inteiro. Todas as caixas
de texto reconhecido também são vetadas, incluindo valores/status pendentes: esta
cabeça não decide sobre remoção de texto. Pixels pretos,
cores e pixels já clareados não entram no passe. As letras brancas de estados são
exemplos de preservação desta cabeça; continuam sob responsabilidade da limpeza
existente de modos/estados.
Somente o interior erodido do componente recebe preenchimento; seu contorno
original permanece intacto, mesmo quando tem a mesma cor do preenchimento.

Depois de decidir a política **somente na validação**, grave no diretório da
rodada `evaluation-frozen.json` com `model_sha256` e `controller_sha256` (hash do
`compare.py`). Só então use `--split test`. O teste rejeita mudanças no modelo,
nas anotações, na origem ou na política congelada. A alteração do teste após
consultar os resultados exige outro conjunto de teste para uma conclusão nova.

Os relatórios comparam pixels-alvo clareados, regiões com >=90% de limpeza,
mudanças adicionais em pixels a preservar, contornos escuros e máscaras protegidas.
Inclua tempo por tela, falhas/QA, exemplos visuais e limitações. Se houver dano,
não promova a candidata para produção só porque a cobertura aumentou. Um novo
artefato experimental não instala nem reintegra segmentação no aplicativo.

## Regressões

```powershell
& $trainPython -m unittest discover -s tools/model_training/tests -v
python -m unittest discover -s tools -p 'test_*.py'
cargo +1.99.1-x86_64-pc-windows-msvc fmt --all -- --check
cargo +1.99.1-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings
cargo +1.99.1-x86_64-pc-windows-msvc test --workspace --locked
```

Mantenha PDFs, imagens, inventários OCR, anotações e pesos derivados de documentos
internos fora do Git. O diretório `.dev/` já é ignorado. A publicação de código
genérico não autoriza publicar os documentos ou o modelo derivado deles.
