> Registro histórico da 4.1.2. O fluxo atual de três etapas, a saída conjunta e a retirada da segmentação estão no [estado 4.1.3](ESTADO_ATUAL.md). Critérios substituídos não descrevem a versão atual.

# Preparação automática da revisão — 4.1.2

## Comportamento

Confirmar recortes valida seleção, arquivos e recortes, abre a revisão e enfileira as telas selecionadas. A tela em foco recebe prioridade; uma comparação pronta pode ser revisada enquanto as demais são preparadas. O contador informa telas prontas sobre o total e o estado efetivo de OCR/ONNX/heurísticas. A fila usa o worker existente, com uma preparação de fundo por vez e prioridade para comandos do operador.

Cada tela reaproveita OCR compatível ou o executa antes de preparar a entrada ONNX pelo caminho do render final. A chave existente controla a segmentação, com limiar fixo de 0.95. Sem modelo válido ou diante de falha de inferência, o OCR permanece disponível e o resultado usa heurísticas. Uma falha de OCR identifica a tela e permite tentar novamente.

Validar e continuar acompanha a fila existente e consome o QA já preparado. Pendências solicitadas de remoção ou de análise direcionam à tela/região correspondente. A exportação usa as mesmas decisões, geometria, entrada de segmentação e política da prévia.

Cancelar mantém telas prontas e resultados válidos já produzidos. Retomar ou tentar novamente agenda o trabalho restante. Abrir sessão e voltar à revisão revalidam as dependências e reaproveitam OCR compatível. A imagem final e o QA podem precisar ser reconstituídos; não são persistidos como novas cópias de imagem dentro da sessão.

## Identidade, cache e consistência

- A geração da sessão, a tela e o ticket descartam respostas atrasadas. Origem/versionamento forte, recorte, inclinação manual e versão do reconhecimento delimitam o OCR reutilizável.
- A preparação também identifica tratamento de barras, preferência ONNX e versão do modelo/contrato. O cache do mapa verifica os pixels reais preparados e o modelo. Editar uma decisão ou filtro posterior reutiliza análises ainda válidas.
- O cache mantém o reconhecimento bruto, antes de escolhas manuais e inclinação manual. Cada tela reaplica suas próprias decisões, incluindo edições feitas enquanto o worker trabalhava e regiões genéricas resolvidas para um número. Preservar uma leitura numa tela não elimina essa leitura do OCR reutilizado por outra. Uma resposta antiga não substitui a revisão atual. Confirmar um recorte alterado agenda apenas as dependências daquela tela.
- O snapshot de validação/exportação inclui versão da origem, decisões, ajustes e identidade do modelo/contrato. Uma mudança exige nova revisão antes da exportação.
- O cache existente mantém até seis mapas e 256 MiB. O worker mantém uma origem decodificada e devolve as imagens da preparação somente para a tela em foco; as demais devolvem metadados e QA.
- Cancelamento é cooperativo: uma chamada nativa em curso pode precisar terminar. A prévia de uma tela pausada não reinicia OCR por um caminho paralelo.

## Faixa acima do título

Após a limpeza da interface da estação, somente linhas externas comprovadamente uniformes acima do título são retiradas. O recorte efetivo é propagado à comparação, ao inventário e à saída. Uma região Proteger ou preservação manual nessa faixa impede sua retirada. O título mantém seus pixels e a centralização.

O ajuste preserva proporções. Pode aumentar o sinótico quando a altura limitava o encaixe; uma imagem limitada pela largura continua precisando de margens. Não redistribui equipamentos nem altera distâncias internas ou a topologia do diagrama.

## Arquivos principais

| Responsabilidade | Arquivos |
|---|---|
| Transição aceita, retomada e recepção | `src/app.rs`, `src/app_workflow.rs`, `src/app_session.rs` |
| Progresso, deduplicação, cancelamento e validação | `src/app_preparation.rs`, `src/app_review_ui.rs` |
| Fila, OCR compatível e render da preparação | `src/worker.rs`, `src/worker/preparation.rs` |
| Identidade de reconhecimento e modelo | `src/model.rs`, `src/ocr.rs`, `src/hmi_seg.rs` |
| Entrada compartilhada e saída | `src/processing.rs`, `src/processing/segmentation.rs`, `src/export.rs` |
| Faixa externa e geometria | `src/processing/title.rs`, `src/processing/regression.rs` |
| Aceitação com fixture neutro | `tools/accept_preparation.py`, `.github/workflows/ci.yml` |

A interface por elemento que já estava em andamento foi preservada em `src/app_elements.rs` e `src/review.rs`. Esta rodada acrescenta preparação, progresso e reaproveitamento ao seu ponto de entrada, sem iniciar outra reformulação geral da interface.

## Verificação reproduzível

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
python -m unittest discover -s tools
python tools/accept_preparation.py
```

As regressões usam contadores e verificam foco primeiro, ausência de duplicações, retorno entre etapas, alteração isolada de recorte, cancelamento, repetição de falhas, retomada de sessão e rejeição de mensagens antigas. Casos adicionais verificam isolamento de decisões/inclinação no cache e a aplicação da decisão mais recente sobre uma região reconhecida durante o processamento. O ensaio nativo isolado usa OCR real e o modelo ONNX sintético existente, confirma reaproveitamento e compara o PNG do ZIP com a prévia pixel a pixel. Também verifica OCR com ONNX desligado ou contrato inválido e invalidação da revisão quando muda o contrato.

O runner copia o binário de testes e o fixture neutro para uma pasta isolada em `evidence/`. Não instala nem substitui um modelo de cliente. O CI executa esse ensaio depois da aceitação do contrato sintético existente, mantendo os demais gates, permissões, SHAs das actions e Rust 1.99.1.

O fixture não treinado comprova integração, não precisão semântica. A qualidade do modelo treinado, DirectML/GPU e uma sessão completa com operadores dependem de amostras/hardware/avaliação específicos. Consulte [Estado atual](ESTADO_ATUAL.md) para resultados e situação de publicação.
