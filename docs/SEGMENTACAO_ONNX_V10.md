# Segmentação ONNX opcional — HMI Migration Tool 4.0

O OCR e as heurísticas operam sem um modelo de segmentação. Não são distribuídos pesos treinados em documentos de cliente.

## Contrato neutro

Use um par local `hmi_canvas_seg.onnx` / `hmi_canvas_seg.json`. O JSON declara schema, nome/hash do modelo, nomes dos tensores, autor, licença, autorização de redistribuição e classes com identificador, papel semântico e ação.

Entrada: RGB f32 dividido por 255 em NCHW `[1,3,H,W]`. Saída: probabilidades pós-softmax `[1,C,H,W]`. Os IDs do modelo são traduzidos pelo mapa JSON; não se presume que um determinado índice seja uma classe estática.

Classes estáticas usam `preserve_static`. Remoções confirmadas e preservações manuais têm prioridade. O instalador verifica integridade antes de gravar. O empacotador só inclui pesos locais com autorização explícita de redistribuição no contrato.

## Verificação

`tests/fixtures/hmi_canvas_seg_synthetic.onnx` é um grafo não treinado que retorna fundo. Ele exercita nomes, shapes, probabilidades e tiles, não precisão semântica. O contrato real do runtime é executado por `cargo test --locked real_model_contract_probabilities_and_cache -- --ignored`.

Consulte [Refatoração 4.0](REFATORACAO_4.0.md) para o progresso da migração.
