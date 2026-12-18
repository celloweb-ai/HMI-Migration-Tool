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
                    Some(texture(ctx, &format!("help-step-{}", idx + 1), &img));
            }
        }
        self.help_textures[idx].clone()
    }

    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.show_help || self.confirm_close {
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
                        (HelpTab::Steps, "Passo a passo", palette().accent),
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
                    .soft_add_sized(
                        [ui.available_width(), 38.],
                        egui::Button::new(
                            RichText::new(tr("Fechar")).strong().color(ui_kit::contrast_text(palette().accent)),
                        )
                        .fill(palette().accent),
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
            .corner_radius(14.)
            .inner_margin(12.)
            .soft_show(ui, |ui| {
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
                        .soft_show(ui, |ui| {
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
                "Use Adicionar arquivos para abrir um PDF, um DOCX ou um lote de imagens. Arrastar e soltar também é aceito.",
                "Ao abrir um PDF ou lote, o programa inicia com Nenhuma página selecionada para evitar processar páginas desnecessárias.",
                "Use Buscar no documento para localizar texto em PDF ou DOCX e navegar com ← Anterior / Próximo → diretamente para a miniatura.",
                "Inspecione as miniaturas, marque as telas desejadas e avance por Delimitar telas. As etapas futuras indicam seus pré-requisitos.",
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
                "Em Precisão e inclinação, use coordenadas em px ou %. Usar página inteira restaura o enquadramento da origem.",
                "Confira cada recorte e use Confirmar recortes para aceitar o lote. O recorte é livre; o app enquadra a saída sem deformação.",
            ],
            shots[1].as_ref(),
        );
        Self::help_section(
            ui,
            "3",
            "Etapa 3 — Configurar, filtros e revisão QA",
            &[
                "Confirmar recortes prepara o lote automaticamente, priorizando a tela em foco. Revise as telas prontas enquanto as demais são processadas. Use Tentar novamente para recuperar falhas.",
                "A aparência original é o padrão. Revise as leituras confirmadas e use Proteger, preservar ou corrigir na região selecionada.",
                "Prévia e exportação usam a mesma geometria final. Arraste o divisor na imagem para comparar as camadas; arraste o fundo para navegar e use os controles de zoom.",
            ],
            shots[2].as_ref(),
        );
        Self::help_section(
            ui,
            "4",
            "Etapa 4 — Exportar ZIP (JPG e PNG)",
            &[
                "O perfil fixo é 3072 × 1806 px. Escolha PNG sem perdas (padrão) ou JPG com qualidade fixa de 95.",
                "O ZIP contém somente imagens. Exporte ou importe o inventário separado em CSV, XLSX ou JSON na etapa 3.",
                "Use Validar e continuar na revisão para verificar o lote. Depois, Exportar ZIP permite escolher o destino. O resultado informa o formato efetivamente gravado.",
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
                "PSD/HIPPS/ESD, limites, tags, unidades e regiões Proteger conservam sua identificação. Novas sessões preservam as cores dos selos.",
                "A remoção de valores exige confirmação numérica. Status reconhecidos seguem suas opções de remoção; símbolos não reconhecidos não são apagados apenas pela forma.",
            ],
            None,
        );
        Self::help_section(
            ui,
            "2",
            "Ordem do pipeline e filtros opcionais",
            &[
                "A análise e a limpeza precedem o enquadramento proporcional. Prévia, QA, inventário e exportação usam a mesma geometria e as proteções do render final.",
                "Tratar imagem degradada aplica redução de ruído conservadora somente quando solicitado. Novas sessões não aplicam nitidez, Dark-Boost ou uniformização de fundo.",
                "Sem blur gaussiano global nem binarização P&B (Otsu): linhas tracejadas (- - -) de 1 px e tons de cinza de vasos e faceplates permanecem intactos.",
            ],
            None,
        );
        Self::help_section(
            ui,
            "3",
            "Ajustes da imagem e QA",
            &[
                "Ajustes Avançados reúne tratamento de imagem degradada, cor personalizada e segmentação quando há modelo válido. Ajustes legados continuam ativos e são identificados; Restaurar ajustes é reversível.",
                "O QA Gate valida dimensões, barras superiores e resíduos de cores. As proteções são transformadas para as coordenadas finais e o resultado aparece na revisão e na exportação.",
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
                    ("Ctrl + Y / Ctrl + Shift + Z", "Refazer"),
                    ("Ctrl + Enter", "Executar ação principal da etapa"),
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
                        RichText::new(tr(key))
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
                "PNG sem perdas (padrão, sRGB) preserva os pixels da imagem normalizada sem artefatos de compressão.",
                "JPG (sRGB) usa qualidade fixa de 95, sem redução automática para atingir um tamanho de arquivo artificial.",
                "Exporte ou importe o inventário separado na etapa 3 em CSV UTF-8, XLSX ou JSON. As coordenadas correspondem à imagem final exportada.",
            ],
            None,
        );
        Self::help_section(
            ui,
            "2",
            "Restauração em alta qualidade e pós-processamento",
            &[
                "A saída usa o perfil fixo 3072 × 1806 px com proporções preservadas e margens quando necessárias. Não há seletor de resolução.",
                "Salve a revisão em .pivision (Ctrl+S). A sessão preserva recortes, decisões e ajustes. A retomada revalida as etapas necessárias.",
            ],
            None,
        );
    }
}
