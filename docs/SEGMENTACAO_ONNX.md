# Segmentação ONNX opcional — HMI Migration Tool 4.1.2

O OCR e as heurísticas operam sem um modelo de segmentação. Não são distribuídos pesos treinados em documentos de cliente.

## Preferência e estado efetivo

Novas sessões guardam a preferência ligada. Em Revisar → Ajustes Avançados, uma única chave aparece quando há um modelo válido instalado. Ligado executa inferência em qualquer cor de canvas, com confiança mínima fixa e centralizada de **0.95**. Desligado pula a inferência. Não há modos Auto/Forçar nem slider de confiança.

Se o modelo estiver ausente, inválido ou falhar, a análise e a exportação continuam pelas heurísticas. Os detalhes informam Modelo indisponível; a preferência continua salva. OCR permanece independente da segmentação.

Confirmar recortes inicia automaticamente a preparação do lote. A segmentação recebe a mesma entrada recortada e tratada pelo render final; mapas compatíveis são reutilizados na revisão e exportação. `python tools/accept_preparation.py` exercita OCR real, cache e equivalência PNG com um modelo sintético isolado. Veja [preparação automática](PREPARACAO_AUTOMATICA_4.1.2.md).

Sessões antigas mapeiam Auto e ForceOn para ligado; Off para desligado. O limiar antigo é ignorado. A gravação mantém somente o booleano da preferência, e desfazer/refazer preservam a mudança. O caminho interno de comparação fiel Original desliga segmentação; não existe botão de preset Original no novo fluxo.

## Contrato neutro

Use um par local `hmi_canvas_seg.onnx` / `hmi_canvas_seg.json`. O JSON declara schema, nome/hash do modelo, nomes dos tensores, autor, licença, autorização de redistribuição e classes com identificador, papel semântico e ação.

Entrada: RGB f32 dividido por 255 em NCHW `[1,3,H,W]`. Saída: probabilidades pós-softmax `[1,C,H,W]`. Os IDs do modelo são traduzidos pelo mapa JSON; não se presume que um determinado índice seja uma classe estática.

Classes estáticas usam `preserve_static`. Remoções confirmadas e preservações manuais têm prioridade. O instalador verifica integridade antes de gravar. O empacotador só inclui pesos locais com autorização explícita de redistribuição no contrato.

## Verificação

`tests/fixtures/hmi_canvas_seg_synthetic.onnx` é um grafo não treinado que retorna fundo. Ele exercita nomes, shapes, probabilidades e tiles, não precisão semântica. O contrato real do runtime é executado por `cargo test --locked real_model_contract_probabilities_and_cache -- --ignored`.

Consulte [Refatoração 4.0](REFATORACAO_4.0.md) para o progresso da migração.

O teste sintético inclui uma tela fora do perfil Silver, reutilização do cache, chave desligada e o limite 0.94/0.95. Ele valida integração, sem avaliar a qualidade de um modelo treinado. DirectML continua inconclusivo; qualidade e aceleração dependem de pesos autorizados, amostras e hardware apropriado.
