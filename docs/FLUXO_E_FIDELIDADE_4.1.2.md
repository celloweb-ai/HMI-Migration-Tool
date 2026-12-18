> Registro histórico da 4.1.2. O fluxo atual de três etapas, a saída conjunta e a retirada da segmentação estão no [estado 4.1.3](ESTADO_ATUAL.md). Critérios substituídos não descrevem a versão atual.

# Fluxo e fidelidade — HMI Migration Tool 4.1.2

Esta rodada implementa os 19 itens do prompt consolidado e incorpora a avaliação funcional posterior. A decisão de produto posterior prevalece sobre as instruções antigas de controles/presets em G02, G04, G05, G07, G08 e U03. As proteções e correções de fidelidade continuam necessárias.

Os pacotes externos de evidências e `relatorio.md` foram dispensados pelo solicitante. Os testes abaixo foram reconstruídos a partir dos critérios descritos, usando fixtures sintéticos e a demonstração do repositório. Não representam reexecução dos 106 cenários externos nem estudo com operadores.

## Contrato do fluxo

**Selecionar telas → Delimitar → Revisar → Exportar.** Adicionar arquivos é a entrada unificada. Recortes têm confirmação por lote. A análise é automática quando necessária, reaproveita OCR válido e verifica a imagem final antes do avanço. Pendências direcionam à tela/região; etapas futuras permanecem condicionadas aos pré-requisitos. Navegar não cria um passo de edição.

**PNG**, **aparência original** e **3072 × 1806 px** são os padrões de novas sessões. JPG é a única alternativa e usa qualidade fixa de 95. A dimensão pertence ao perfil do app. Não foi medido o limite de upload em bytes num servidor PI Vision.

A seleção fica na primeira etapa; a exportação apresenta o resumo sem repetir seleção, formato ou resolução. Inventário CSV/XLSX/JSON é uma ação secundária da revisão. A sessão mantém recortes, decisões manuais e retomada; desfazer/refazer recalculam o avanço. Um ZIP concluído permanece identificado como histórico depois de alterações.

## Matriz de entrega

Os nomes dos testes permitem localizar as regressões no checkout. O CI valida o SHA da branch com MSVC; os ensaios locais usam Rust 1.99.1, Windows x64 e linker GNU. As contagens finais e o estado de publicação estão em [Estado atual](ESTADO_ATUAL.md).

| ID | Causa ou requisito e correção | Arquivos principais | Evidência dirigida e resultado |
|---|---|---|---|
| F03 | A busca DOCX usava somente o membro de mídia. Cada desenho recebe um ordinal de ocorrência; contexto e busca preservam essa identidade. Sessões sem ordinal têm fallback conservador. | `model.rs`, `ingest/docx.rs`, `ingest.rs`, `worker.rs` | `docx_search_keeps_occurrence_identity_transform_order_and_legacy_sources`: três figuras, mídia reutilizada, espelho, ordem e sessão legada. Passou. |
| F06 | Limites do objeto PDF estavam em coordenadas diferentes do raster. A conversão usa os pontos/pixels do PDFium, como a extração de texto. | `ingest.rs`, `ingest/regression.rs` | `image_object_crop_matches_rendered_bounds_for_rotations_and_offset_cropboxes`: 0/90/180/270° com/sem CropBox deslocado; IoU > 0,97. Passou. |
| F08 | DOCX era admitido antes da decodificação. Todas as ocorrências são decodificadas/transformadas antes da substituição; lote parcial informa descartes, lote totalmente inválido falha. | `ingest.rs`, `ingest/regression.rs`, `app_regression.rs` | `docx_import_rejects_all_undecodable_media_and_reports_partial_admission` e `a_failed_replacement_import_keeps_the_project_and_its_save_state`. Passaram. |
| F10 | Uma tag maior que a sobreposição não cabia inteira em nenhum tile. Janelas adicionais nativas cobrem as transições detectadas e substituem fragmentos truncados, com deduplicação. | `ocr/paddle.rs` | `hybrid_pdf_recovers_wide_and_small_tags_at_native_tile_seams`: PDF híbrido real sintético, PT-915/FT-926, controle deslocado e tag pequena na emenda, CPU. Passou separadamente. |
| F11 | Remover todos os espaços incorporava o rótulo à tag. A interpretação preserva fronteiras e continua aceitando sufixos separados. | `ocr.rs`, `export.rs` | `adjacent_label_is_not_joined_to_tag_and_keeps_its_value_unit_association`: RX-901 e 100-PT-101 A, com leitura/unidade. Passou. |
| F21 | A exportação procurava o primeiro texto normalizado. A associação usa ID da região por página. | `export.rs`, `inventory.rs` | `repeated_tag_spellings_keep_each_occurrences_value_and_unit_in_all_formats`: duas grafias na mesma tela e ocorrência noutra tela, CSV/XLSX/JSON. Passou. |
| F22 | Snapshot era criado antes da validação da importação. Agora somente uma mudança válida cria a transação. | `app_inventory_ui.rs`, `app_session.rs`, `app.rs`, `app_regression.rs` | `rejected_and_unchanged_inventory_imports_preserve_state_and_a_valid_edit_has_one_undo`: rejeição/no-op preservam estado e ZIP; edição válida tem um desfazer. Passou. |
| F24 | O resumo consultava configurações atuais em vez das executadas. O relatório guarda formato, dimensões e assinatura do snapshot; disparos duplicados são recusados. | `export.rs`, `app_export_ui.rs`, `app.rs`, `app_regression.rs` | `export_snapshot_reports_actual_png_then_jpg_and_rejects_duplicate_dispatches`: dois ZIPs reais, decodificação PNG/JPG, troca simulada durante tarefa, recuperação de falha. Passou. |
| G01 | Restauração anterior à paleta deixava passes finais alterar identificadores. Máscaras semânticas e manuais acompanham rotação, AA, enquadramento e acabamento. QA considera a proveniência final, inclusive o suporte de reamostragem. | `processing.rs`, `processing/appearance.rs`, `processing/filters.rs`, `safety.rs`, `experion_theme.rs` | `safety_identifiers_and_manual_keep_survive_every_final_pass_and_dark_background`: PSD/HIPPS/ESD/HH/LL e símbolo verde, A/B com mesma geometria, fundo escuro/matizado, monocromático e combinação de filtros. Pixels interiores iguais; traço externo legível. Passou. |
| G02 | Política de selos dependia da limpeza de status. O motor aplica a política explícita independentemente. A decisão posterior retira neutralização da criação de sessões novas, preservando-a nas legadas. | `safety.rs`, `model.rs`, `app_review_ui.rs` | Matriz de preservação/neutralização × status ligado/desligado em `safety.rs`, com Proteger prioritário. Passou. |
| G03 | Conversão e margens seguiam fundos diferentes. Canvas, rotação e letterbox compartilham a cor efetiva; proteção semântica atravessa a conversão. A opção global monocromática fica fora do fluxo novo. | `processing.rs`, `processing/filters.rs`, `experion_theme/palette.rs` | A/B de G01 verifica RGB 195/204/211 no corpo e margem, com monocromático ligado/desligado; teste de cor estática e canvas saturado verifica QA. Passaram. |
| G04 | Tolerância RGB isolada apagava linhas fracas. Uniformização está desligada e sem controle novo. O caminho legado exige evidência espacial e preserva linhas contínuas/tracejadas finas; a paleta não captura mais uma diferença de quatro níveis como fundo. | `processing/filters.rs`, `experion_theme/palette.rs`, `model.rs` | `legacy_snap_reduces_flat_noise_but_preserves_faint_solid_and_dashed_lines`: 188 sobre 192, textura e traço escuro. Passou. |
| G05 | Nitidez criava halos em transições já fortes. O caminho legado protege essas transições e mantém ganho numa borda desfocada. Novas sessões mantêm nitidez e Dark-Boost inativos, sem sliders. | `processing/filters.rs`, `processing/appearance.rs`, `model.rs` | `unsharp_keeps_clean_edges_exact_and_improves_a_soft_edge` e `tinted_source_strokes_and_faceplate_aa_remain_readable_on_dark_canvas`. Passaram. Tempos de raio são diagnósticos, sem limite fixo de latência. Novo perfil de desfoque aguarda amostras típicas. |
| G06 | Uma margem fixa em torno do texto deixava molduras SHOW/CTRL. A limpeza usa a moldura comprovada por bordas contínuas; faixa inferior exige evidência de estação. | `experion_theme.rs`, `experion_theme/borders.rs` | `wide_show_and_ctrl_frames_follow_only_the_selected_rules_and_keep_neighbors`, `lower_strip_requires_station_evidence_and_preserves_display_content` e borda interrompida de readout. Passaram; tubos vizinhos preservados. |
| G07 | Presets e resets contradiziam o resultado. A decisão posterior substitui presets por aparência original e tratamento opcional conservador; um único Restaurar ajustes abrange a seção e informa efeitos legados. | `model.rs`, `app_review_ui.rs`, `app_regression.rs`, `help_ui.rs` | `restoring_image_adjustments_is_one_reversible_edit_and_keeps_region_decisions`, testes de migração e remoção por região. Reset e desfazer/refazer preservam o contrato. |
| G08 | Modos redundantes, limiar variável e restrição Silver. A preferência é booleana, inferência em qualquer canvas, limiar central 0.95, fallback com estado explícito, sem dependência do OCR. | `hmi_seg.rs`, `processing/segmentation.rs`, `model.rs`, `app_review_ui.rs`, `session.rs` | Contrato ONNX sintético nativo, canvas não Silver, Off sem inferência, 0.94 rejeitado/0.95 aceito, migração Auto/ForceOn/Off, save/load/undo/redo. Passaram. Não mede precisão treinada ou GPU. |
| U01 | Trava 16:9 e remoção de borda duplicavam a delimitação. Controles e lógica exclusiva foram retirados; alças livres, precisão, página inteira e análise de margem automática permanecem. | `app.rs`, `app_canvas.rs`, `model.rs` | Regressões de recorte, conservação de regiões manuais fora do recorte atual, sessão e fluxo. |
| U02 | Resolução era uma decisão repetida em dois lugares. Settings::size fixa 3072 × 1806, leitura de perfis legados migra saída sem alterar recorte; geometria antiga do inventário ainda é compreendida. | `model/resolution.rs`, `model.rs`, `processing/geometry.rs`, `export.rs`, `app_export_ui.rs` | Geometria horizontal/vertical/rotação e round-trip, migração de todos os perfis, ZIPs reais de F24 e paridade PNG da aceitação. |
| U03 | Navegação permitia saltos sem confirmação. Elegibilidade central, aprovação de recorte por fonte/transformação, validação assíncrona, foco em pendência e retomada opcional. Resultado histórico não é apagado por edição. | `app_workflow.rs`, `app.rs`, `app_session.rs`, `app_smoke.rs`, `worker.rs`, `session.rs`, `history.rs` | `workflow_gates_future_steps_keeps_approvals_and_handles_stale_and_failed_validation`, retomada/undo/redo e F08/F22/F24; smoke visual passa pelos mesmos pré-requisitos. Verificação interativa registrada abaixo. |

## Decisões de produto que substituem instruções concorrentes

- **G02:** novas sessões preservam a cor identificadora de selos; nenhuma chave global de neutralização no fluxo. O motor continua respeitando políticas explicitamente salvas.
- **G04:** uniformização desativada nas sessões novas e controle retirado. A correção do caminho legado não autoriza reaplicar o efeito em todos os projetos.
- **G05:** nenhum controle de Dark-Boost, força ou raio de nitidez em projetos novos. Tratar imagem degradada é explícito, bilateral 15%. Um novo perfil de desfoque depende de validação representativa.
- **G07:** não existem presets concorrentes Original/PI Vision/Escaneado. A base preserva aparência; ajustes legados são visíveis e reversíveis.
- **G08:** chave avançada somente com modelo local válido, limiar 95% fixo e estado efetivo nos detalhes. A preferência não é perdida no fallback.
- **U03:** uma entrada de arquivos, confirmação por lote, revisão por pendência, um seletor de formato e resumo de exportação. Arquivo/Ajuda/Preferências guardam utilitários; métricas técnicas ficam nos detalhes.

Placeholders não são oferecidos em projetos novos. Sessões antigas continuam desenhando o que foi salvo até restauração explícita. Proteções gerais de rótulos/limites não podem ser desligadas pelo fluxo novo. Unidades são preservadas normalmente e podem ser removidas por região.

## Conversão de símbolos e leituras

Preenchimentos comprovados de bombas com tag e geometria compatíveis são uniformizados com o cinza do canvas, preservando anéis, base e conexões. M/A e asteriscos são recuperados somente no contexto de uma unidade/célula de modo. A interpretação geométrica de número/unidade não descarta um dígito isolado por haver espaço largo até a unidade. Correções de caixas só ampliam concordâncias independentes dentro de limites proporcionais ao glifo.

Uma cor vermelha ambígua não autoriza apagar conteúdo estático. O QA direciona à região para preservar ou confirmar sua natureza. Ensaios com documentos particulares permanecem locais; capturas, documentos, hashes e modelos de cliente não integram este repositório ou a distribuição.

## Pares visuais e método

Os ensaios são A/B com entrada, recorte e geometria iguais; variam aparência/efeito explicitamente. Os arquivos sintéticos em `docs/fidelity/` registram selos e proteções, canvas matizado/escuro, linha fraca e nitidez. A nitidez compara imagem limpa e desfocada com/sem filtro. Os tempos são da máquina e build medidos; não são promessa de latência.

## Limites e validação operacional

Os testes automatizados não substituem medição de tempo, intervenções e retrabalho com operadores. Permanecem necessários ensaios representativos com imagem limpa, PDF multipágina, DOCX de figuras reutilizadas, scan inclinado e tela com leituras duvidosas. Não foi certificado um perfil monocromático novo nem fundo escuro para todas as telas. O caminho legado recebe proteções e regressões dirigidas, sem generalizar a precisão semântica do reconhecimento.

DirectML continua **inconclusivo**. O contrato ONNX sintético valida integração e limiar, sem certificar modelo treinado. Limites de servidor PI Vision dependem do ambiente de destino. Os resultados remotos devem ser conferidos para o SHA da entrega; uma execução verde anterior não valida o código novo.
