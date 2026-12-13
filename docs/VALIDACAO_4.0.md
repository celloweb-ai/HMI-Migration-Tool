# Validação — HMI Migration Tool 4.0.0

Resultados locais de 13 de dezembro de 2026. Os documentos e as capturas reais permanecem fora do repositório; o pacote inclui somente resumos genéricos de validação.

## OCR e tempo

Comparação entre os executáveis 3.1.1 e 4.0.0 na mesma máquina, com a mesma captura raster de 3590×1973 px, sessão/configurações idênticas, segmentação desativada e cache isolado. Foram três rodadas alternadas, sem compilação ou outro ensaio do app em paralelo. A 4.0 usou CPU com ONNX Runtime 1.23.2 e PP-OCRv6 Tiny/Small.

| Medida | 3.1.1 | 4.0.0 |
|---|---:|---:|
| OCR frio, mediana | 41,663 s | 8,196 s |
| Inspeção CLI completa, mediana | 50,069 s | 16,008 s |
| Tags | 43 | 43 |
| Valores confirmados da referência | 21 | 21 |

O tempo do OCR caiu **80,3%** nesse caso. Os 21 valores corresponderam em texto e posição nas três rodadas, sem seleções extras. Quatro leituras de tags antes truncadas ficaram completas. A inspeção CLI inclui processamento e gravação de imagens de diagnóstico; seu tempo não representa apenas o reconhecimento nem a latência da interface.

No fixture sintético PT-BR, o executável final reconheceu **13 de 13** itens, incluindo acentos, cedilha, unidade °C e identificadores de segurança. O valor e sua unidade podem ocupar regiões distintas, conferidas na mesma linha.

Em novo processo com cache já preenchido, o trecho OCR medido passou de 17,4 ms para 602,0 ms: a 4.0 revalida hashes dos modelos e runtimes. Essa medida não é a latência do cache RAM dentro da interface. O fingerprint dos modelos é memorizado durante o processo.

## Fidelidade e interface

A inspeção real conferiu a preservação do título longo e a remoção dos 21 valores confirmados, mantendo unidades e proteções estáticas. Valores ambíguos continuam exigindo revisão manual; o benchmark não afirma que todos os valores possíveis da tela foram reconhecidos. Avisos do QA permanecem visíveis.

As regressões automatizadas cobrem identidade de pixels no preset Original, PSD, fundo sem halos, coordenadas finais, fontes reais junto a unidades, título sem região OCR, linhas finas, temas claros/escuros, escala duplicada, ICC, DOCX e enquadramento. As 20 capturas da interface verificam idiomas, temas, comparação, zoom, janela mínima, exportação e ajuda. As quatro imagens embutidas da ajuda foram regeneradas na 4.0.

## Verificações

- 150 testes unitários comuns e um teste de CLI real aprovados.
- Contrato ONNX sintético aprovado em execução própria; o fixture não é treinado nem comprova precisão de segmentação.
- 11 testes Python, fmt, Clippy sem avisos, cargo-audit e cargo-deny aprovados.
- Seis avisos de manutenção de dependências transitivas sem correção disponível; nenhuma vulnerabilidade foi suprimida para aprovar as auditorias.

O portátil passou nas **15 verificações** do autoteste com cache isolado, incluindo OCR real, texto PDF, exportação em lote, dimensões, ZIP somente com imagens, proteção contra sobrescrita, bloqueio de área genérica, cancelamento, pixels, PSD, fundo sem halos e geometria/QA. `self-test.json` acompanha o pacote. Os resumos opcionais de OCR/interface precisam corresponder ao SHA-256 do executável de origem; relatórios antigos sem essa vinculação não são reutilizados.

A verificação de DLLs e o gate de neutralidade do pacote passaram. As DLLs VC++ aparecem somente na raiz; os runtimes CPU e DirectML ficam separados. `SHA256SUMS.txt` cobre o conteúdo distribuído.

O [workflow Windows](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/workflows/ci.yml) publica o resultado dos checks e o artefato portátil de cada commit.

## Limites de evidência

O benchmark real cobre uma captura raster. O PDF original completo não estava disponível, portanto cinco testes opcionais que dependem dele não foram executados nesta rodada. PDF sintético e ingestão continuam cobertos pelos testes e autoteste. Não há medição concluída de aceleração GPU.

O gate de neutralidade cobre a árvore atual e o pacote novo. Commits, tags e artefatos históricos anteriores não foram purgados. ASUO e MSUO permanecem distintos, sem uma substituição não sustentada por fonte do fabricante. O escopo de importação de N16 foi mantido.
