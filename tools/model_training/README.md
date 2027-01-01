# Experimento local de segmentação visual

Ferramentas para anotar telas de referência, treinar uma saída de preenchimento
neutro e comparar a candidata com o render real do aplicativo. Este diretório não
é carregado pelo app, pelo instalador ou pelo empacotador. Não treina o OCR.

O modelo v12 continua incorporado ao aplicativo 4.1.8. O controlador de produção
e seus testes estão documentados em [Integração v12](../../docs/INTEGRACAO_MODELO_V12.md).
`promote.py` valida o hash da candidata e altera somente metadados de
identificação antes de criar o asset distribuível; não altera pesos ou operações.
O benchmark agora identifica versão do app, modelo e política e recusa um cache
de outra revisão. Preserve as referências históricas e use outra pasta de dados
ao gerar referências para o aplicativo integrado.

O modelo original mantém suas sete classes e seus pesos. Uma cabeça adicional
recebe RGB e as características originais de refinamento: 4.497 parâmetros na
piloto, ou 11.297 com `--wide`. A
saída `fill_probs` distingue superfícies cinza de equipamentos/seletores de
contornos, textos, unidades, setas e símbolos estáticos. Um treinamento desta
cabeça não demonstra melhoria das sete classes originais.

## Dados e revisão

Use uma configuração **privada** em `.dev/`, com os caminhos dos PDFs, as páginas
selecionadas e os nomes dos membros ONNX/JSON do ZIP original. `prepare.py` extrai
o raster dominante de cada página e registra hashes, dimensões, origem e split.
Cada documento e cada hash de PDF pertence a uma única partição. Para variantes entre documentos, declare o mesmo identificador em `scenes` por número de página. Agrupe variações
da mesma família no mesmo split e execute `split_audit.py` antes do treinamento.
Antes de treinar, execute também `novelty.py <dados> <dados-da-rodada-anterior>`.
Ele compara as telas do teste final com todas as telas já avaliadas, por hash RGB
e sobreposição dos contornos. Revise os pares e exclua layouts repetidos antes
de treinar. Uma tela avaliada anteriormente deixa de ser um teste inédito.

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
& $trainPython tools/model_training/novelty.py .dev/experimento/data .dev/rodada-anterior/data
& $trainPython tools/model_training/parity.py .dev/experimento/data $ortPython
& $trainPython tools/model_training/train.py .dev/experimento/data .dev/experimento/run-01 --epochs 60
& $trainPython tools/model_training/verify_export.py .dev/experimento/data .dev/experimento/run-01 $ortPython
```

O treino lê rótulos somente de treino/validação. Escolhe o checkpoint por F2 da
decisão por componente, com penalização de regiões negativas selecionadas e F2
de pixels como desempate, em limiar fixo de 0,95.
Preserva os pesos originais, registra a semente e exporta sem reescrever o grafo
original. `verify_export.py` usa outro processo/ambiente para verificar paridade
ONNX Runtime/PyTorch e ausência de mudança da saída semântica original.

Para repetir o treino com maior capacidade e foco nos resíduos, use por exemplo:

```powershell
& $trainPython tools/model_training/train.py .dev/experimento/data .dev/experimento/run-02 --epochs 40 --wide --normalize --hard-reference .dev/rodada-anterior/best.pt --patience 12 --min-epochs 20
```

`--normalize` calcula média/escala somente nos exemplos de treino. A referência
anterior aumenta o peso dos preenchimentos difíceis somente nesse conjunto.
A perda combina pixels anotados e a decisão no núcleo sólido usada na aplicação.
`--patience` interrompe após um platô da validação; o relatório distingue o máximo
configurado, as épocas concluídas e o checkpoint escolhido. Patches em bordas
recebem cinza RGB neutro; erosões locais equivalentes evitam alocações da imagem
inteira por objeto. `snapshot.py` exporta um checkpoint concluído para sondagens
imutáveis de validação enquanto uma rodada ainda está em execução.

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
Componentes já claros ou vetados pelas proteções são descartados antes da
inferência. A máscara de aplicação é a mesma; isso reduz trabalho sem afrouxar
as proteções. `--reference-model <candidata-anterior.onnx>` compara ambas as
candidatas com a mesma entrada, geometria, máscaras e política corrigida.

Depois de decidir a política **somente na validação**, congele o protocolo e
execute o comando abaixo. A exportação deve ter passado pela paridade, e a
comparação de validação deve estar concluída e sem novos danos de preservação.

```powershell
& $trainPython tools/model_training/freeze_evaluation.py .dev/experimento/data .dev/experimento/run-01 .dev/experimento/PROTOCOL.md --reference-model .dev/rodada-anterior/canvas_fill_candidate.onnx
& $trainPython tools/model_training/compare.py .dev/experimento/data .dev/experimento/run-01 $ortPython --split test --reference-model .dev/rodada-anterior/canvas_fill_candidate.onnx
```

Use a mesma referência também na comparação de validação. O arquivo
`evaluation-frozen.json` registra hashes dos pesos, da referência, do protocolo,
das anotações, das origens e dos auxiliares de pré-processamento/inferência.
Só então use `--split test`. O teste rejeita mudanças no modelo,
nas anotações, na origem ou na política congelada. A alteração do teste após
consultar os resultados exige outro conjunto de teste para uma conclusão nova.

Os relatórios comparam pixels-alvo clareados, regiões com >=90% de limpeza,
mudanças adicionais em pixels a preservar, contornos escuros e máscaras protegidas.
Inclua tempo por tela, falhas/QA, exemplos visuais e limitações. Se houver dano,
não promova a candidata para produção só porque a cobertura aumentou. Um novo
artefato experimental não instala nem reintegra segmentação no aplicativo.

`report.py` aceita `--model-version v12` e `--protocol <arquivo>`. Reporta redução
relativa dos resíduos, delta absoluto, telas beneficiadas, comparação com a
candidata anterior e intervalo exploratório por página. O critério de relevância
é declarado antes do teste: redução residual de pelo menos 25%, benefício em pelo
menos três telas inéditas, limite inferior positivo no intervalo por página e
zero dano adicional nas proteções medidas. A decisão também exige inspeção
visual de todas as alterações e paridade do PNG final pelo teste Rust
`fit_model_comparison_candidates`. Não é uma certificação de toda a imagem.

## Regressões

```powershell
& $trainPython -m unittest discover -s tools/model_training/tests -v
python -m unittest discover -s tools -p 'test_*.py'
cargo +1.99.1-x86_64-pc-windows-msvc fmt --all -- --check
cargo +1.99.1-x86_64-pc-windows-msvc clippy --workspace --all-targets --locked -- -D warnings
cargo +1.99.1-x86_64-pc-windows-msvc test --workspace --locked
```

Mantenha PDFs, imagens, inventários OCR, anotações e checkpoints experimentais
fora do Git. O diretório `.dev/` já é ignorado. Somente o asset v12 explicitamente
promovido para integração faz parte de `assets/models/`; essa entrega não inclui
os documentos de origem nem autoriza publicar outros artefatos privados.

## Verificação anterior à promoção

O congelamento usa o esquema 3 e deve preceder a criação de `comparison-test`.
Preserve as avaliações antigas em diretórios separados. Compare as mesmas telas nas duas
partições com o controlador atual. Execute `fit_model_comparison_candidates` depois da
comparação para vincular os PNG nativos às verificações de renderização final.

`promote.py <origem.onnx> <destino.onnx> --sha256 <digest> --root <dados> --protocol <arquivo>`
verifica a identidade do protocolo, dos dados e do controlador, a paridade ONNX, a
cobertura por tela, alterações indevidas e a melhoria medida no teste reservado.
A geração local de um candidato exige revisão visual independente antes de sua adoção.
O processo não altera o modelo incorporado automaticamente.


### Promotion evidence added in4.1.14

The public `promote.py source destination --sha256 HASH --root DATA --protocol PROTOCOL` command remains available. `--data-root` is an alias; the candidate run is the source directory. Promotion still changes identification metadata only and does not install weights into the application.

Evaluation freezes keep schema3 and remain exclusive/create-once, before final-test inference. New freezes bind the promotion/report policy and the Rust render source digest. `build.rs` hashes every recursive `src/**/*.rs` file plus `Cargo.toml`, `Cargo.lock` and `build.rs`, including UTF8 relative paths and bytes. This identifies those sources, not compiler, native dependencies, hardware or driver. Final-render evidence is produced by the frozen native benchmark and binds candidate, controller, source digest, summaries, baseline and final rasters.

After complete validation/test comparisons and render parity, run `python tools/model_training/promotion_gate.py DATA RUN PROTOCOL --write-review-template RUN/visual-review.json` to create a **pending** review template. An independent reviewer must actually inspect all changed components and final screens, record identity/time/conclusion, explicitly approve each screen and resolve all findings. The gate validates a current attestation; it cannot prove that a human inspected the images. Missing/stale/partial evidence blocks promotion. Historical freezes are preserved and cannot be regenerated after observing final-test inference to obtain approval. No bypass flag is provided. Synthetic tests are not candidate quality evidence.
