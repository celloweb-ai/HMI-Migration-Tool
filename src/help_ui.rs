use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum HelpTab {
    #[default]
    Steps,
    PrecisionCrop,
    FiltersQa,
    Shortcuts,
    QualityExport,
}

const HELP_SCREENSHOT_BYTES: [&[u8]; 4] = [
    include_bytes!("../assets/help/step1_select.png"),
    include_bytes!("../assets/help/step2_crop.png"),
    include_bytes!("../assets/help/step3_review.png"),
    include_bytes!("../assets/help/step4_export.png"),
];

impl App {
    fn help_shot(&mut self, ctx: &egui::Context, idx: usize) -> Option<TextureHandle> {
        if self.help_textures[idx].is_none() {
            if let Ok(img) = image::load_from_memory(HELP_SCREENSHOT_BYTES[idx]) {
                self.help_textures[idx] =
                    Some(texture(ctx, &format!("help-step-{}", idx + 1), img));
            }
        }
        self.help_textures[idx].clone()
    }

    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.show_help || self.confirm_close {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.show_help = false;
            return;
        }
        let shots = [
            self.help_shot(ctx, 0),
            self.help_shot(ctx, 1),
            self.help_shot(ctx, 2),
            self.help_shot(ctx, 3),
        ];
        egui::Modal::new(egui::Id::new("user-help-modal"))
            .frame(
                egui::Frame::new()
                    .fill(palette().panel)
                    .corner_radius(14.)
                    .stroke(Stroke::new(1.0_f32, palette().border))
                    .inner_margin(24.),
            )
            .show(ctx, |ui| {
                ui.set_width(780.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(tr("Guia de uso — Passo a passo"))
                            .size(21.)
                            .strong()
                            .color(palette().text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("F1")
                                .small()
                                .strong()
                                .color(palette().accent),
                        );
                    });
                });
                ui.label(
                    RichText::new(tr(
                        "Fluxo completo offline: da importação do PDF/DOCX/imagem até o pacote JPG e PNG para o PI Vision.",
                    ))
                    .small()
                    .color(palette().muted),
                );
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    for (tab, label, color) in [
                        (HelpTab::Steps, "Passo a passo", TEAL),
                        (HelpTab::PrecisionCrop, "Recorte preciso", palette().accent_alt),
                        (HelpTab::FiltersQa, "Filtros e QA Gate", palette().violet),
                        (HelpTab::QualityExport, "Qualidade e exportação", palette().emerald),
                        (HelpTab::Shortcuts, "Atalhos e mouse", palette().amber),
                    ] {
                        if ui_kit::anim_toggle_pill(
                            ui,
                            &format!("help-tab-{label}"),
                            self.help_tab == tab,
                            tr(label),
                            color,
                            30.0,
                            "",
                        )
                        .clicked()
                        {
                            self.help_tab = tab;
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("help-content")
                    .max_height(500.)
                    .show(ui, |ui| match self.help_tab {
                        HelpTab::Steps => Self::help_steps(ui, &shots),
                        HelpTab::PrecisionCrop => Self::help_precision_crop(ui),
                        HelpTab::FiltersQa => Self::help_filters_qa(ui),
                        HelpTab::Shortcuts => Self::help_shortcuts(ui),
                        HelpTab::QualityExport => Self::help_quality_export(ui),
                    });
                ui.separator();
                if ui
                    .add_sized(
                        [ui.available_width(), 38.],
                        egui::Button::new(
                            RichText::new(tr("Fechar")).strong().color(Color32::WHITE),
                        )
                        .fill(TEAL),
                    )
                    .clicked()
                {
                    self.show_help = false;
                }
            });
    }

    fn help_section(
        ui: &mut egui::Ui,
        number: &str,
        title: &str,
        bullets: &[&str],
        shot: Option<&TextureHandle>,
    ) {
        egui::Frame::new()
            .fill(palette().subtle)
            .stroke(Stroke::new(1.0_f32, palette().border))
            .corner_radius(8.)
            .inner_margin(12.)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(format!("{number}. {}", tr(title)))
                        .strong()
                        .size(15.)
                        .color(palette().accent),
                );
                ui.add_space(4.);
                for item in bullets {
                    ui.label(format!("• {}", tr(item)));
                }
                if let Some(tex) = shot {
                    ui.add_space(8.);
                    let max_w = ui.available_width().min(680.0);
                    let aspect = tex.size_vec2().y / tex.size_vec2().x.max(1.0);
                    let size = Vec2::new(max_w, (max_w * aspect).min(380.0));
                    egui::Frame::new()
                        .fill(palette().panel)
                        .stroke(Stroke::new(1.0_f32, palette().border))
                        .corner_radius(6.)
                        .inner_margin(4.)
                        .show(ui, |ui| {
                            ui.add(egui::Image::new(tex).fit_to_exact_size(size));
                        });
                }
            });
        ui.add_space(8.);
    }

    fn help_steps(ui: &mut egui::Ui, shots: &[Option<TextureHandle>; 4]) {
        Self::help_section(
            ui,
            "1",
            "Etapa 1 — Selecionar telas",
            &[
                "Use + Abrir PDF / DOCX para carregar um documento completo por vez, ou + Adicionar imagens para carregar vários PNG, JPG, BMP ou TIFF simultaneamente.",
                "Ao abrir um PDF ou lote, o programa inicia com Nenhuma página selecionada para evitar processar páginas desnecessárias.",
                "Use Buscar no documento para localizar texto em PDF ou DOCX e navegar com ← Anterior / Próximo → diretamente para a miniatura.",
                "Clique uma vez em qualquer miniatura para ampliá-la em tela cheia com zoom; marque as desejadas ou dê duplo clique para abrir na Etapa 2.",
            ],
            shots[0].as_ref(),
        );
        Self::help_section(
            ui,
            "2",
            "Etapa 2 — Delimitar display (Crop)",
            &[
                "Clique em Detectar molduras do lote para localizar automaticamente apenas a área do display, ignorando cabeçalhos, carimbos, marcas d'água laterais e bordas brancas.",
                "Refine qualquer lado arrastando as 8 alças quadradas nos cantos e bordas com auxílio da lupa 4× ao vivo.",
                "Use os campos em px ou % na barra lateral para ajuste exato, ou clique em Remover bordas brancas.",
                "Opcional: clique sobre uma área na imagem para proteger um texto ou marcar um valor manualmente.",
            ],
            shots[1].as_ref(),
        );
        Self::help_section(
            ui,
            "3",
            "Etapa 3 — Configurar, filtros e revisão QA",
            &[
                "Clique em Extrair tags do lote (OCR) para reconhecer tags, unidades, valores dinâmicos, timers (02:00:00) e flags (M/L/SI/MOS/MSUO) gerando a prévia limpa.",
                "Escolha um preset rápido (Padrão AVEVA PI Vision #C0C0C0, PDF Escaneado / JPG ou Original) e abra Ajustes Avançados se precisar calibrar Bilateral Denoise, Dark-Boost, Unsharp Mask ou Super-resolução.",
                "A prévia roda em proxy (~1000 px) com debounce para resposta imediata e exibe o painel QA Review (QA Gate), permitindo clicar nos alertas para comparar Original vs. Normalizada.",
            ],
            shots[2].as_ref(),
        );
        Self::help_section(
            ui,
            "4",
            "Etapa 4 — Exportar ZIP (JPG e PNG)",
            &[
                "Escolha a resolução alvo (PI Vision 3072×1806, Full HD, 2K, Experion 3702×1940, 4K ou 8K) e o formato: JPG compacto, PNG sem perdas ou JPG + PNG sem perdas.",
                "Marque se deseja incluir a lista de tags originais em .txt e/ou .xlsx no mesmo pacote.",
                "Clique em Exportar telas em um ZIP e confira os arquivos gerados, o relatório do QA Gate e o resumo dos filtros no manifest.json.",
            ],
            shots[3].as_ref(),
        );
    }

    fn help_filters_qa(ui: &mut egui::Ui) {
        Self::help_section(
            ui,
            "1",
            "Limpeza Experion PKS → AVEVA PI Vision",
            &[
                "Recorte automático das barras superiores do Experion Station (abas, paginação << < 1 > >>) e remoção de bordas residuais de 1–3 px.",
                "Remoção de triângulos de alarme ativos (▲ e ▼ amarelos/verdes/ciano com !), neutralização de selos vermelhos (PSD, U, T, R, L) para cinza #878787 mantendo letras brancas, limpeza de réguas de nível em vasos e ocultação opcional de SHOW FQI / CTRL : FPSO | IOC.",
                "Limpeza de timers dinâmicos (02:00:00), flags de modo/qualidade (B, L, H, LL, HH, M, SI, MOS, MSUO), fragmentos à esquerda das unidades e 0% ao lado de válvulas.",
            ],
            None,
        );
        Self::help_section(
            ui,
            "2",
            "Ordem fixa do pipeline e filtros automáticos",
            &[
                "Sequência exata: Recorte → Denoise Bilateral (se ativo) → Limpeza OCR/Inpainting → Area Filter → Real-ESRGAN / Lanczos3 → Background Snap → Dark-Boost → Unsharp Mask → Grayscale Guard.",
                "Filtros automáticos: Background Snap (#C0C0C0 ou paleta ±4), Area Filter (<12 px órfãos), Grayscale Guard (remove franjas coloridas residuais) e Auto Unsharp pós-ampliação.",
                "Sem blur gaussiano global nem binarização P&B (Otsu): linhas tracejadas (- - -) de 1 px e tons de cinza de vasos e faceplates permanecem intactos.",
            ],
            None,
        );
        Self::help_section(
            ui,
            "3",
            "Filtros manuais, Presets e QA Gate",
            &[
                "Ajustes Avançados reúne Bilateral Denoise (ideal para PDFs escaneados/JPGs), Dark-Boost (luminância < 110), Força/Raio do Unsharp Mask e Real-ESRGAN 4× (Automático < 1400 px, Forçar ou Desativado).",
                "O QA Gate valida automaticamente dimensões exatas, ausência da barra superior do Experion e contagem residual de pixels saturados (vermelho, amarelo e ciano), registrando tudo no manifest.json.",
            ],
            None,
        );
    }

    fn help_precision_crop(ui: &mut egui::Ui) {
        Self::help_section(
            ui,
            "1",
            "Detecção automática sem bordas brancas",
            &[
                "A detecção analisa tanto objetos embutidos do PDF quanto a densidade visual da página renderizada, separando o bloco do display por calhas brancas.",
                "Cabeçalhos de documento, carimbos inferiores e textos verticais de margem (ex.: UNCONTROLLED WHEN PRINTED) são descartados automaticamente.",
                "Ao final, todas as 4 bordas passam por aparo pixel a pixel para eliminar margens brancas ou franjas claras.",
            ],
            None,
        );
        Self::help_section(
            ui,
            "2",
            "Ajuste manual de alta precisão",
            &[
                "Use Ctrl + roda do mouse para dar zoom próximo da borda desejada e Space + arrastar (ou botão do meio) para navegar.",
                "Arraste uma das 8 alças brancas (cantos ou meios das bordas) do retângulo de recorte; a lupa 4× e as guias de alinhamento mostram o pixel exato.",
                "Alterne a unidade entre px e % na barra lateral para digitar coordenadas inteiras de pixel ou ajustar com 0,01% de passo.",
                "Use Copiar recorte para selecionadas quando todas as páginas do documento tiverem o display na mesma posição.",
            ],
            None,
        );
    }

    fn help_shortcuts(ui: &mut egui::Ui) {
        egui::Grid::new("help-shortcuts-grid")
            .num_columns(2)
            .striped(true)
            .spacing([20., 8.])
            .show(ui, |ui| {
                ui.label(RichText::new(tr("Atalho / Ação")).strong());
                ui.label(RichText::new(tr("Função")).strong());
                ui.end_row();
                for (key, desc) in [
                    ("Ctrl + O", "Adicionar arquivos (PDF, DOCX, imagens)"),
                    ("Ctrl + S", "Salvar sessão (.pivision)"),
                    ("Ctrl + Z", "Desfazer última alteração"),
                    ("Ctrl + 0", "Ajustar imagem à janela (Fit)"),
                    ("Ctrl + Roda", "Aumentar / diminuir zoom no cursor"),
                    ("Space + Arrastar", "Mover imagem com zoom (pan)"),
                    ("Botão do meio", "Mover imagem com zoom (pan)"),
                    ("Alt + ← / PgUp", "Ir para tela selecionada anterior"),
                    ("Alt + → / PgDn", "Ir para próxima tela selecionada"),
                    ("Delete", "Excluir caixa/região selecionada"),
                    (
                        "Duplo clique (Etapa 1)",
                        "Selecionar cartão e abrir Etapa 2",
                    ),
                    ("Esc", "Fechar modal ou cancelar ferramenta ativa"),
                    ("F1", "Abrir ou fechar esta ajuda"),
                ] {
                    ui.label(
                        RichText::new(key)
                            .monospace()
                            .strong()
                            .color(palette().accent),
                    );
                    ui.label(tr(desc));
                    ui.end_row();
                }
            });
    }

    fn help_quality_export(ui: &mut egui::Ui) {
        Self::help_section(
            ui,
            "1",
            "Escolha entre JPG compacto e PNG sem perdas",
            &[
                "JPG compacto (qualidade 92–95%, sRGB, limite de 2 MB): gera arquivos leves, reduzindo automaticamente a qualidade entre 95% e 92% para caber abaixo de 2 MB.",
                "PNG sem perdas (sRGB, sem limite de 2 MB): preserva 100% da nitidez em textos pequenos, linhas finas e cores industriais sem artefatos de compressão.",
                "JPG + PNG sem perdas: inclui ambos os formatos no ZIP; se o JPG exceder 2 MB em alguma tela, o PNG sem perdas é preservado com aviso no relatório.",
            ],
            None,
        );
        Self::help_section(
            ui,
            "2",
            "Restauração em alta qualidade e pós-processamento",
            &[
                "A saída padrão para AVEVA PI Vision é 3072×1806 px (com opções Full HD, 2K, Experion 3702×1940, 4K e 8K) enquadrada proporcionalmente com Lanczos3 + Auto Unsharp leve.",
                "Quando o modelo opcional realesrgan_x4.onnx estiver presente na pasta models/, telas menores que 1400 px usam Real-ESRGAN 4× automaticamente antes do ajuste final.",
                "Salve o trabalho a qualquer momento em arquivo .pivision (Ctrl+S): os parâmetros de presets e filtros avançados são preservados na sessão e registrados no manifest.json.",
            ],
            None,
        );
    }
}
