# Estado atual — HMI Migration Tool 3.1.0

Retrato verificado em **4 de dezembro de 2026**, baseado nos fontes do commit [`9ac8581`](https://github.com/celloweb-ai/HMI-Migration-Tool/commit/9ac8581dfac740eadf34066cbb02143d272d9811), nas evidências locais e no GitHub público. Alterações posteriores exigem nova conferência; esta página não é um painel em tempo real.

## Recursos implementados

| Área | Estado na 3.1.0 |
|---|---|
| Plataforma | Desktop Rust, Windows 10/11 x64, uso offline do pacote completo. |
| Entradas | PDF, PNG/JPG/JPEG/BMP/TIF/TIFF e imagens raster de DOCX. |
| Seleção/recorte | Cartões, intervalos/filtro, molduras automáticas, ajuste manual e cópia de recorte. |
| Reconhecimento | Paddle PP-OCRv5 + OCRS/RTen, texto nativo PDF, candidatos e decisões manuais. |
| Desempenho OCR | Cache automático com invalidação por origem/modelos/pipeline, decisões manuais reaplicadas, kernels CPU otimizados e reconhecimento manual em segundo plano. |
| Limpeza | Máscaras numéricas, heurísticas de status, bordas, controles e níveis conforme as opções. |
| Segmentação v10 | Auxílio opcional em CPU, tiles sobrepostos, sessão/mapa em cache, Auto/Forçar/Desativado e confiança ajustável. |
| Revisão | Dois painéis/comparação, divisória na imagem, zoom/navegação, título preservado e sliders com valor editável. |
| Saídas | JPG/PNG, TXT/XLSX opcionais, manifesto/instruções, falhas por tela e preservação de ZIP existente. |
| Persistência | Sessão `.pivision` referenciando origens; preferências e caches locais separados. |
| Resoluções | Full HD, 2K/QHD, 4K, 8K, PI Vision 3072×1806 e Experion 3702×1940. |

Os arquivos v10 estão no Git. Assets OCR/runtime adicionais são provisionados por hashes. Sem v10, o app mantém heurísticas; o pacote local validado o inclui. Real-ESRGAN é outro modelo opcional, fora do provisionamento padrão.

## Limitações atuais

- Saída raster: sem SVG, vetorização/reconstrução de símbolos ou criação automática de objetos no PI Vision.
- Sem aprovação formal por elemento, lista mestra, `project.toml` ou conexão com PI Server/ambiente OT.
- DOCX fornece imagens raster incorporadas; sem renderização integral de páginas Word ou suporte a DOC/WMF/EMF nesse fluxo.
- OCR, heurísticas e modelo podem deixar resíduos, confundir números/status e alterar contornos. Há proteções e prioridades, sem garantia de preservação perfeita. A comparação ampliada da validação ainda mostra pequenas diferenças em contornos de campos.
- O QA Gate não verifica semanticamente todos os elementos. Confira a 100% e no arquivo exportado, mesmo com QA aprovado.
- O backend v10 é CPU, sem DirectML/GPU habilitado.
- O custo depende de resolução, documento, computador e cache. Métricas de treinamento do modelo não são benchmark do app.
- Sessões referenciam arquivos locais, sem incorporá-los. A sessão de `--inspect` corresponde à página inspecionada.
- JPG tem limite de 2.000.000 bytes e qualidade mínima de 92. PNG evita perdas de compressão e o limite do JPG, sem recuperar detalhes já perdidos.

## Validação e distribuição

| Evidência | Resultado verificado |
|---|---|
| Verificação local | `cargo check`, formatação e Clippy sem avisos aprovados. |
| Suíte Rust local | 102 testes passaram, zero falhas; seis ignorados na suíte comum. |
| Ignorados | Cinco dependem de PDFs locais; o sexto é o contrato real v10. Não são 108 testes executados/aprovados. |
| Contrato real v10 | Executado separadamente e aprovado: tensor, probabilidades, tiles parciais e cache. |
| Assets opcionais | Três testes Python aprovados: ausência, integridade e nomes de arquivos. |
| Interface local | 20 estados capturados, sem erros reportados e sem gravar preferências. |
| Portátil local | Autoteste aprovado: OCR, PDF sintético, lote, formatos, manifesto, bloqueios e cancelamento. ZIP/hashes verificados. |
| Tela real local | Uma página, 43 tags reconhecidas e 21 valores marcados: QA aprovado com v10 ligado/desligado, título idêntico, nenhum valor removido ganhou tinta e nenhum preservado perdeu tinta nos recortes avaliados. Verificação pontual, sem avaliação exaustiva de telas/classes. |
| CI do commit de referência | [Execução 47410950171](https://github.com/celloweb-ai/HMI-Migration-Tool/actions/runs/47410950171) falhou em **Provision offline assets**; compilação, testes, auditorias e empacotamento posteriores foram pulados. |
| Release pública verificada | [v3.0.3](https://github.com/celloweb-ai/HMI-Migration-Tool/releases/tag/v3.0.3). O push dos fontes 3.1.0 não publicou uma nova release do ZIP. |

Relatórios/evidências locais ficam fora do Git. Documentos, sessões e imagens do cliente não são necessários para ler/compilar os fontes e não entram no pacote. Testes que dependem desses materiais permanecem opcionais.

O workflow Windows está configurado para provisionamento, formatação, Clippy, testes, auditorias e empacotamento/aceitação. Isso descreve as etapas previstas; a execução acima registra as efetivamente concluídas. Veja [Actions](https://github.com/celloweb-ai/HMI-Migration-Tool/actions) para execuções posteriores.

Durante a revisão documental, a checagem local detectou conversão LF/CRLF do JSON v10 pelo checkout Windows, alterando seu SHA-256. Os bytes originais foram restaurados e os atributos Git dos dois assets foram definidos como `-text`. A preservação foi verificada com os filtros Git de checkout Windows; essa verificação não equivale à conclusão de um novo CI completo.

## Documentação revisada

| Arquivo/grupo | Papel e tratamento |
|---|---|
| [README](../README.md) | Instalação, recursos, limites e desenvolvimento. |
| [LEIA-ME](../LEIA-ME.md) | Manual rápido do pacote. |
| [Guia](GUIA_DE_USO.md) | Operação, revisão, diagnóstico e sessões. |
| [Histórico](../CHANGELOG.md) | Alterações por versão, mantendo o contexto anterior. |
| [Integração v10](SEGMENTACAO_ONNX_V10.md) | Contrato/comportamento implementados, sem promessas de GPU/vetorização. |
| [README do diretório de modelos](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/runtime/models/README_ORT_RUST_v10.md) | Referência para o contrato canônico em docs/, sem duplicar o manual. |
| [Prompt histórico](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/main/runtime/models/Prompt) | Solicitação original identificada como histórica, sem tratá-la como tarefa pendente. |
| `LICENSE` e `runtime/licenses/` | Textos legais preservados. O Markdown libjpeg-turbo pertence à licença/proveniência. |
| PDF, DOC/DOCX, ODT e RTF de documentação | Nenhum desses formatos está versionado no repositório verificado. PDF/DOCX nos manuais são entradas do app. |

O empacotador copia Markdown da raiz e `docs/` e gera inventários legais conforme as dependências resolvidas. Documentos de `release/`, evidências e caches são derivados locais. Uma nova distribuição deve ser gerada dos fontes e documentos atuais.

## Fontes da revisão

As descrições foram confrontadas com [CLI](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/cli.rs), [configurações](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/model.rs), [importação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/ingest.rs), [interface](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/app.rs), [comparação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/viewer.rs), [OCR/cache](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/ocr.rs), [processamento](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/processing.rs), [segmentação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/hmi_seg.rs), [exportação](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/src/export.rs), [empacotamento](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/tools/package.py) e [workflow](https://github.com/celloweb-ai/HMI-Migration-Tool/blob/9ac8581dfac740eadf34066cbb02143d272d9811/.github/workflows/ci.yml). Hashes e métricas de origem do modelo foram preservados.
