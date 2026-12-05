# Segmentação UARU v10 no HMI Migration Tool 3.1.1

Integração implementada, revisada em **5 de dezembro de 2026**. O modelo classifica pixels da área útil da tela HMI para auxiliar OCR e heurísticas. Não reconstrói objetos vetoriais nem configura o PI Vision.

O contrato real e a aceitação do pacote foram aprovados no [CI da 3.1.1](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127), referente ao commit `2e6ffe5`. O [pacote validado](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47523052127/artifacts/15934887372) inclui os dois assets abaixo; veja o [estado da distribuição](ESTADO_ATUAL.md#validação-e-distribuição).

## Arquivos e integridade

Os dois arquivos v10 estão versionados em `runtime/models/`. Sua presença no Git não os torna obrigatórios para executar o app: ausência ou falha mantém as heurísticas.

| Arquivo | SHA-256 |
|---|---|
| `uaru_hmi_canvas_seg_v10.onnx` (101.267 bytes; Opset 13) | `a3e56c59367ee39d7a5b23779b4b5b907f43a2e040abcd661649f5c0e12f0fca` |
| `uaru_hmi_canvas_seg_v10.json` | `707fa7bd5dd723063383fea6abc40823532503c4baebedd63508016a8d4deb7d` |

O manifesto é [runtime/asset-manifest.json](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/runtime/asset-manifest.json). Build valida os opcionais presentes; empacotamento inclui os válidos em `models/` junto ao EXE. Os assets OCR/runtime remotos têm provisionamento independente.

Para reinstalar do bundle, execute na raiz:

```powershell
python tools/install_hmi_seg.py "C:\caminho\uaru_hmi_canvas_seg_v10_ort_bundle.zip"
python tools/fetch_assets.py --verify-optional --offline
```

O instalador valida ambos os conteúdos antes de gravar. A descoberta do ONNX prioriza `<pasta-do-exe>/models` e depois `CARGO_MANIFEST_DIR/runtime/models`. O app não baixa o modelo durante o uso.

Os dois assets têm atributo Git `-text` para preservar seus bytes também no Windows. A conversão LF/CRLF do JSON altera o hash, mesmo sem alterar os dados interpretados; não edite/reformate esse arquivo para atualizar a documentação.

## Contrato de tensores

| Tensor | Nome | Contrato usado pelo app |
|---|---|---|
| Entrada | `input` | `f32`, `[1,3,H,W]`, RGB em NCHW, canais divididos por 255. |
| Saída | `probs` | `f32`, `[1,7,H,W]`, probabilidades pós-Softmax. |

O modelo declara dimensões dinâmicas; a integração usa batch 1 por tile. Nome, shape, probabilidades finitas/intervalo e soma próxima de 1 são verificados antes da limpeza. O mapa guarda argmax e confiança por pixel.

| ID | Classe | Uso |
|---|---|---|
| 0 | `background_canvas` | Fundo; sem limpeza dinâmica por essa classe. |
| 1 | `static_pipe_equip` | Proteção adicional de linhas/equipamentos. |
| 2 | `static_text_label` | Proteção adicional de textos, rótulos e unidades. |
| 3 | `dynamic_value_box` | Limpeza complementar quando a remoção de valores está ativa. |
| 4 | `dynamic_mode_badge` | Apoio à limpeza de modo/status com verificações adicionais. |
| 5 | `alarm_indicator` | Complemento a alarmes coloridos conforme as opções de alarme/bordas. |
| 6 | `process_symbol` | Proteção adicional de símbolos; sem vetorização. |

## Execução implementada

Código em [hmi_seg.rs](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/src/hmi_seg.rs), [processing/segmentation.rs](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/src/processing/segmentation.rs) e [ocr.rs](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/src/ocr.rs).

- Reutiliza `ocr::shared_ort_environment`, com `ort = 2.0.0-rc.15` e ONNX Runtime 1.23.2. Não cria outro ambiente global.
- Backend **CPU**, sessão protegida por mutex; DirectML/GPU não está habilitado nesta versão.
- Tiles **512×512**, overlap **32 px**, descarte de **16 px** nas bordas internas; reconstrução de tiles parciais nas dimensões do recorte, dentro do limite de pixels do app.
- Inferência após preparar recorte/chrome, limitada ao canvas de processo detectado. O título mantido na normalizada fica fora dessa área.
- Cache da sessão e do mapa recente, dependente de pixels, dimensões, área e identidade do modelo. Confiança e opções de limpeza são reaplicadas sobre o mapa.
- Ausência/falha registra aviso local e mantém heurísticas; a interface mostra disponibilidade/carregamento/erro.

O recorte atual detecta a geometria da tela; não usa o exemplo antigo de retirar uma faixa fixa de 85 px. Escala, título e chrome variam com o documento.

## Configurações e colaboração

`Settings` usa defaults retrocompatíveis: `onnx_seg_mode = Auto` e `onnx_seg_threshold = 0.65`. Os controles ficam em **Configurar e revisar → Segmentação ONNX v10**. Não há flags CLI específicas; essas opções podem estar na sessão.

| Modo | Regra |
|---|---|
| `Auto` | Amostra o fundo: pelo menos 10% das amostras com cada canal em 192 ±12. |
| `ForceOn` | Dispensa a verificação do fundo, mantendo a dependência do modelo válido. |
| `Off` | Não executa a segmentação. |

A classe 3 segue **Remover valores**; a 4 segue status/controles; a 5 segue alarmes/bordas. Componentes conectados têm limites de tamanho e verificações de geometria. Badges exigem confiança de pelo menos 0,75 ou apoio de caixa candidata, além das demais proteções.

Classes 1/2/6 acrescentam proteção estática. Tags/unidades conhecidas e decisões manuais de preservar áreas também são consideradas. Remoções numéricas confirmadas pelo OCR e limpezas geométricas validadas têm prioridade nos conflitos tratados, evitando repintar números e indicadores removidos. A limpeza complementar da classe 3 remove componentes de tinta e sua franja, preservando fundos neutros e traços estruturais. A restauração estática usa os pixels após o denoise e respeita as limpezas já confirmadas, incluindo o filtro de pequenos resíduos. Candidatos numéricos não são automaticamente promovidos a badges.

A limpeza de resíduos mantém os pixels estáticos na análise da conectividade das bordas. A proteção semântica é aplicada na decisão de alterar os pixels; assim, uma linha parcialmente protegida não é fragmentada em um falso resíduo. A regressão específica e a comparação ampliada da tela real estão descritas na [auditoria 3.1.1](AUDITORIA_3.1.1.md#qualidade-e-conflitos-de-processamento).

A classificação pode falhar: fundo, escala e origem influenciam o resultado. Confira símbolos, badges e contornos; ajuste confiança, preserve áreas ou compare com `Off`.

## Validação e métricas

Testes unitários verificam RGB/NCHW, tiles/junções, consultas, fallback e rejeição de saídas inválidas. Testes de limpeza cobrem proteções, decisões manuais, opções globais, preenchimento local e prioridades OCR/heurísticas. O contrato real é separado:

```powershell
cargo test --locked real_model_contract_probabilities_and_cache -- --ignored
```

Requer runtime e modelo; verifica probabilidades em 512×512, tiles parciais de 513×513 e cache. Foi executado separadamente e aprovado tanto localmente quanto no CI de referência. Aprovar esse contrato não mede a precisão em todas as telas.

`evaluation_metrics` no JSON contém **metadados da avaliação de origem**, não resultados reproduzidos pelo app nem garantia de latência. A integração não sustenta a promessa anterior de 98% de precisão do aplicativo ou cerca de um segundo por tela. Veja o escopo das [validações disponíveis](ESTADO_ATUAL.md#validação-e-distribuição).

`--inspect` emite `onnx_seg_mask` e `onnx_seg_cleanup` quando o v10 é aplicado. Os traces distinguem classificação e limpeza final sem alterar a origem. A máscara de diagnóstico é construída somente quando o trace foi solicitado; prévia e exportação comuns evitam esse trabalho. O manifesto e a inspeção registram se a segmentação foi efetivamente aplicada.

[Prompt histórico](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/runtime/models/Prompt) preserva a solicitação original identificada como histórica. O contrato atual está neste documento e no código.
