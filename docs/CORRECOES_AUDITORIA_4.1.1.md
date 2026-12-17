# Correções dos 23 findings — HMI Migration Tool 4.1.1

A rodada implementa os 23 findings da auditoria da 4.1.0, seguindo P1, P2 e P3. O pipeline interno passa para 10, invalidando análises antigas que não contemplam as correções de geometria e identidade da origem. Os arquivos de sessão continuam usando `.pivision`, com leitura de versões anteriores e revalidação do OCR quando necessária.

## Rastreabilidade

| Finding | Correção | Regressão/validação |
|---|---|---|
| F01 · P1 · PDF rotacionado | Bounds dos caracteres são transformados pelo próprio PDFium; agrupamento considera o espaço da página antes da rotação. | `native_pdf_tokens_match_pixels_for_page_rotations_and_crop_boxes`: 0/90/180/270°, com e sem CropBox deslocado e com recorte parcial. |
| F02 · P1 · Tinta numérica restaurada | Captura safety identifica componentes do identificador/contorno; exclui regiões vizinhas na margem. | `numeric_cleanup_survives_a_neighboring_limit_snapshot`: pixel apagado na máscara permanece apagado no resultado. |
| F03 · P1 · Exclusão de PNG alheio | Diretório exclusivo `thumbnails-v5` e nomes `hmi-thumb-<hash>` reconhecidos pela poda e limpeza. | `corrupt_cache_is_rebuilt_and_disk_budget_evicts_old_entries` conserva PNG comum e PNG com nome hexadecimal, enquanto remove uma entrada própria. |
| F04 · P2 · Contraste sobrescrito | Restauração dos identificadores ocorre antes da transferência de fundo/contraste. | `protected_limits_follow_dark_background_contrast`: limite e rótulo equivalente permanecem claros sobre fundo escuro. |
| F05 · P2 · Neutralização altera remoção | Política de cor é restrita a interlocks; remover limite tem precedência própria. | `seal_color_policy_does_not_override_limit_removal`, testes da matriz de preservação e `describe()`. |
| F06 · P2 · Origem obsoleta | `SourceVersion` contém SHA-256; reuso do digest depende do ChangeTime do SO, fora da janela recente de três segundos, com orçamento de entrada e cache limitado. PDF, texto, pixels e miniaturas usam a mesma revisão. | `same_size_and_restored_mtime_do_not_hide_changed_content` e teste do cache de pixels com BMP de mesmo tamanho/data e cores diferentes. |
| F07 · P2 · Inventário congela OCR | Linhas inalteradas preservam proveniência e confirmação; apenas uma edição efetiva se torna decisão manual. | `unchanged_inventory_does_not_turn_automatic_tags_into_manual_overrides`, incluindo atualização posterior da tag e edição explícita. |
| F08 · P2 · Resultado de outro projeto | Tarefas/respostas carregam geração do projeto; novas gerações substituem filas e respostas antigas são descartadas. CLI recusa arquivos junto de `--session`. | `a_previous_project_cannot_receive_imported_pages_after_loading_a_session`, `a_new_project_replaces_queued_work_and_rejects_old_generations` e CLI real. |
| F09 · P2 · OCR não marca alterações | Aplicar análise automática atualiza o estado persistível e invalida relatório anterior. | `automatic_analysis_marks_the_loaded_project_as_unsaved`. |
| F10 · P2 · Abertura perde trabalho | Troca de sessão oferece salvar/descartar/cancelar; falha/cancelamento de salvamento conserva o projeto. | `session_replacement_honors_cancel_save_and_discard`, além das regressões de falha de gravação atômica. |
| F11 · P2 · Importação inválida limpa projeto | Importação prepara o resultado antes de substituir o projeto; erro, cancelamento e excesso de páginas mantêm o estado anterior. | `a_failed_replacement_import_keeps_the_project_and_its_save_state`. |
| F12 · P2 · Sessão salva não reabre | Leitura/gravação compartilham invariantes; serialização é limitada durante a escrita; valores não finitos são recusados. | `saving_rejects_unloadable_sessions_and_preserves_the_previous_file` e `serialization_stops_before_crossing_the_budget`. |
| F13 · P2 · Dimensões incompatíveis | Admissão e decoder compartilham limites de área/eixos; documentos respeitam o orçamento de páginas. | `raster_admission_and_decoder_share_axis_limits`, incluindo BMP 16.001×2. |
| F14 · P2 · Alpha descartado | Entrada transparente é composta sobre fundo branco antes de OCR/limpeza; rotação DOCX usa a composição correta. | `transparent_pixels_are_composited_before_original_preset_rendering`, com alpha zero e intermediário. |
| F15 · P2 · Ação de unidade incorreta | Inventário consulta a política de remoção compartilhada com o pipeline. | `unit_policy_in_the_inventory_matches_the_renderer`, preservação e remoção global. |
| F16 · P2 · Expansão XLSX antecipada | Leitura incremental de células, limites antes de materialização e orçamento da conversão para CSV. | `sparse_xlsx_coordinates_are_rejected_before_dense_materialization`: arquivo pequeno com célula no extremo da grade. |
| F17 · P2 · Navegação fora da geometria | Prévia entrega `ImageGeometry`; foco, comparação e sincronização mapeiam pontos/escala da origem para a saída. | `tag_navigation_uses_final_letterbox_coordinates_and_associations_are_cached` e `synchronized_zoom_maps_the_same_source_point_through_letterbox`. |
| F18 · P2 · Associações repetidas | Contagem e linhas ficam em cache por revisão; tabela calcula associações sob demanda. Barreira da próxima tag é calculada uma vez; exportação acumula apenas nomes únicos. | Regressão de reuso do mesmo `Arc`, invalidação por edição e testes existentes de associação/exportação determinística. |
| F19 · P2 · Instaladores não reproduzíveis | Receita, ferramentas fixadas, integridade e validação de MSI/Setup passam a integrar `tools/` e CI. | 3 novos testes Python; build local verifica cada arquivo do MSI e o MSI incorporado no Setup. CI acrescenta instalação, autoteste e desinstalação. |
| F20 · P2 · Windows mínimo divergente | MSI e Setup consultam o mesmo build do Windows e exigem mínimo 10240, x64 e instalação por usuário. | Teste das duas receitas e condição compilada no MSI; teste de instalação real no runner suportado. |
| F21 · P3 · Cancelamento por página | Token é verificado entre tiles, lotes rec-only e etapas; resultado cancelado não é aplicado à página. | `cancellation_between_recognition_batches_prevents_the_next_native_call` e `a_cancelled_ocr_request_never_reads_or_changes_the_page`. |
| F22 · P3 · Etapa sem efeito | `restore_static` e seu ramo inalcançável são removidos; preservação safety tem caminho explícito. | Regressões safety, renderização e autoteste de fidelidade. |
| F23 · P3 · Sucesso de exportação obsoleto | Invalidação persistível limpa o relatório; navegação usa invalidação visual separada. | `export_status_survives_navigation_but_is_invalidated_by_an_edit`. |

Os fontes das regressões estão em [ingestão](../src/ingest/regression.rs), [safety](../src/safety.rs), [modelo de revisão](../src/model/source_revision.rs), [inventário](../src/inventory.rs), [sessões](../src/session.rs), [controlador](../src/app_regression.rs), [visualizador](../src/viewer.rs), [OCR](../src/ocr/paddle.rs) e [instaladores](../tools/test_installers.py).

## Validação da rodada

As verificações locais do conjunto de correções passaram com **176 testes unitários Rust, 1 teste de CLI e 18 testes Python**. Clippy com `-D warnings` e o gate de neutralidade passaram. Os seis testes opcionais continuam fora da execução comum: o contrato sintético ONNX é executado separadamente; cinco testes dependem do PDF real ausente deste checkout.

O portátil 4.1.1 passou no autoteste e no gate de neutralidade. A receita de instaladores foi exercitada localmente sobre esse pacote, sem instalá-lo: 711 arquivos do MSI foram extraídos e comparados, e o MSI incorporado no Setup foi conferido. A aceitação remota, incluindo instalação/desinstalação real, é registrada pelo [workflow Windows](../.github/workflows/ci.yml).

O CI também revelou duas diferenças do ambiente Windows que foram corrigidas na branch: caminhos temporários com alias 8.3 precisam da mesma normalização dos arquivos verificados; gravações rápidas podem compartilhar o mesmo timestamp. Por isso digests recentes são recalculados. A [documentação de tempos de arquivo da Microsoft](https://learn.microsoft.com/en-us/windows/win32/sysinfo/file-times) descreve diferenças de resolução e momento de atualização entre sistemas de arquivos.

O CI mantém Rust 1.99.1, permissões e SHAs das actions, fmt, Clippy, testes, audit e deny. Acrescenta compiladores de instalador fixados e instalação/desinstalação no runner descartável, com verificação integral do payload instalado. Veja [Instaladores Windows](INSTALADORES_WINDOWS.md).

## Limites e compatibilidade

- Cancelamento é cooperativo: uma chamada nativa já iniciada pode terminar antes de o pedido ser concluído; não há promessa de interrupção instantânea do runtime.
- Em sistemas de arquivos sem ChangeTime confiável, o digest é recalculado. O SHA é armazenado por revisão, sem reler o documento em cada frame da interface.
- A limpeza reconhece o cache antigo no diretório padrão dedicado. PNGs antigos na raiz de uma pasta personalizada não são apagados automaticamente, pois podem ser arquivos do usuário.
- Os formatos de entrada e a opcionalidade do modelo de segmentação permanecem os documentados. O fixture sintético não comprova precisão de um modelo treinado de produção.
- As correções não transformam o QA de cores/dimensões em certificação geral de nitidez ou semântica. Os riscos R01–R05 registrados separadamente na auditoria não são apresentados como findings adicionais corrigidos.
- O teste de plataforma verifica as receitas e a execução no Windows suportado do runner; não houve execução desta rodada em Windows 7/8, ARM64 ou matriz de GPUs.

O [estado atual](ESTADO_ATUAL.md) distingue os fontes, a aceitação e a publicação. Uma execução verde anterior à rodada não é evidência do commit novo; use o run correspondente ao SHA atualizado.
