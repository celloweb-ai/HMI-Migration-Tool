use super::*;
use std::sync::OnceLock;

#[derive(Default)]
pub(super) struct HelpState {
    topic: usize,
    query: String,
    review: Option<ReviewHelp>,
    guide_close: Option<(Rect, Rect)>,
}

impl HelpState {
    pub(super) fn guide_close_geometry(&self) -> Option<(Rect, Rect)> {
        self.guide_close
    }
    pub(super) fn guide_close_visible(&self, viewport: Rect) -> bool {
        self.guide_close.is_some_and(|(button, clip)| {
            button.is_finite()
                && button.is_positive()
                && clip.is_finite()
                && viewport.contains_rect(button)
                && clip.contains_rect(button)
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum ReviewHelp {
    Preservation,
    Rules,
    Diagnostics,
}

struct Chapter {
    title: String,
    blocks: Vec<Block>,
    searchable: String,
}

enum Block {
    Heading(String),
    Paragraph(String),
    Bullet(String),
    Code(String),
}
impl Block {
    fn text(&self) -> &str {
        match self {
            Self::Heading(text) | Self::Paragraph(text) | Self::Bullet(text) | Self::Code(text) => {
                text
            }
        }
    }
}

fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| {
            Some(match c {
                '\u{0300}'..='\u{036f}' => return None,
                'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                'í' | 'ì' | 'î' | 'ï' => 'i',
                'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
                'ú' | 'ù' | 'û' | 'ü' => 'u',
                'ç' => 'c',
                other => other,
            })
        })
        .collect()
}

fn flush_paragraph(chapter: &mut Option<Chapter>, paragraph: &mut Vec<String>) {
    if !paragraph.is_empty() {
        if let Some(chapter) = chapter {
            chapter.blocks.push(Block::Paragraph(paragraph.join(" ")));
        }
        paragraph.clear();
    }
}

/// The embedded manuals use headings, paragraphs, lists and fenced commands.
/// Parsing once keeps the in-app guide and the shipped Markdown in sync.
fn parse_guide(source: &str) -> Vec<Chapter> {
    // Convert the manuals' inline links to readable file references before
    // indexing. Fenced examples must retain the exact command text.
    let links = regex::Regex::new(r"\[([^\[\]\n]+)\]\(([^()\n]+)\)").unwrap();
    let plain = |text: &str| {
        links
            .replace_all(text, "$1 ($2)")
            .replace("**", "")
            .replace('\u{0060}', "")
    };
    let mut result = Vec::new();
    let mut chapter: Option<Chapter> = None;
    let mut paragraph = Vec::new();
    let mut code: Option<Vec<String>> = None;
    for line in source.lines() {
        let line = line.trim_end();
        let fence = line.starts_with("~~~") || line.as_bytes().starts_with(b"\x60\x60\x60");
        if fence {
            flush_paragraph(&mut chapter, &mut paragraph);
            if let Some(lines) = code.take() {
                if let Some(chapter) = &mut chapter {
                    chapter.blocks.push(Block::Code(lines.join("\n")));
                }
            } else {
                code = Some(Vec::new());
            }
            continue;
        }
        if let Some(lines) = &mut code {
            lines.push(line.to_owned());
            continue;
        }
        if let Some(title) = line.strip_prefix("## ") {
            flush_paragraph(&mut chapter, &mut paragraph);
            if let Some(previous) = chapter.take() {
                result.push(previous);
            }
            chapter = Some(Chapter {
                title: title.to_owned(),
                blocks: Vec::new(),
                searchable: String::new(),
            });
            continue;
        }
        if chapter.is_none() {
            continue;
        }
        if line.trim().is_empty() {
            flush_paragraph(&mut chapter, &mut paragraph);
        } else if let Some(heading) = line.strip_prefix("### ") {
            flush_paragraph(&mut chapter, &mut paragraph);
            chapter
                .as_mut()
                .unwrap()
                .blocks
                .push(Block::Heading(heading.to_owned()));
        } else if let Some(item) = line.strip_prefix("- ") {
            flush_paragraph(&mut chapter, &mut paragraph);
            chapter
                .as_mut()
                .unwrap()
                .blocks
                .push(Block::Bullet(item.to_owned()));
        } else if line.split_once(". ").is_some_and(|(number, _)| {
            !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())
        }) {
            flush_paragraph(&mut chapter, &mut paragraph);
            chapter
                .as_mut()
                .unwrap()
                .blocks
                .push(Block::Paragraph(line.to_owned()));
        } else {
            paragraph.push(line.trim().to_owned());
        }
    }
    if let Some(lines) = code {
        if let Some(chapter) = &mut chapter {
            chapter.blocks.push(Block::Code(lines.join("\n")));
        }
    }
    flush_paragraph(&mut chapter, &mut paragraph);
    if let Some(chapter) = chapter {
        result.push(chapter);
    }
    for chapter in &mut result {
        chapter.title = plain(&chapter.title);
        for block in &mut chapter.blocks {
            match block {
                Block::Heading(text) | Block::Paragraph(text) | Block::Bullet(text) => {
                    *text = plain(text);
                }
                Block::Code(_) => {}
            }
        }
        chapter.searchable = folded(&format!(
            "{}\n{}",
            chapter.title,
            chapter
                .blocks
                .iter()
                .map(Block::text)
                .collect::<Vec<_>>()
                .join("\n")
        ));
    }
    result
}

fn chapters() -> &'static [Chapter] {
    static PT: OnceLock<Vec<Chapter>> = OnceLock::new();
    static EN: OnceLock<Vec<Chapter>> = OnceLock::new();
    match crate::localization::language() {
        Language::Portuguese => {
            PT.get_or_init(|| parse_guide(include_str!("../docs/GUIA_DE_USO.md")))
        }
        Language::English => EN.get_or_init(|| parse_guide(include_str!("../docs/USER_GUIDE.md"))),
    }
}

fn wording(pt: &'static str, en: &'static str) -> &'static str {
    match crate::localization::language() {
        Language::Portuguese => pt,
        Language::English => en,
    }
}

fn matching(guide: &[Chapter], query: &str) -> Vec<usize> {
    let query = folded(query);
    guide
        .iter()
        .enumerate()
        .filter(|(_, chapter)| {
            query
                .split_whitespace()
                .all(|term| chapter.searchable.contains(term))
        })
        .map(|(i, _)| i)
        .collect()
}

pub(super) fn handle_shortcuts(ctx: &egui::Context, open: &mut bool, state: &mut HelpState) {
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
        *open = !*open;
        state.review = None;
    }
    if *open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        *open = false;
        state.review = None;
    }
}

impl App {
    pub(super) fn open_user_guide(&mut self) {
        self.shell.help.review = None;
        self.shell.show_help = true;
    }

    pub(super) fn open_review_help(&mut self, topic: ReviewHelp) {
        self.shell.help.review = Some(topic);
        self.shell.show_help = true;
    }

    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        self.shell.help.guide_close = None;
        if self.shell.show_help && !self.shell.confirm_close {
            if let Some(topic) = self.shell.help.review {
                let response = egui::Modal::new(egui::Id::new("review-help-modal"))
                    .show(ctx, |ui| {
                        ui.set_width((ctx.content_rect().width() - 64.).clamp(280., 700.));
                        let mut edit_rules = false;
                        egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 180.).max(100.)).show(ui, |ui| {
                            match topic {
                                ReviewHelp::Preservation => {
                                    ui.heading(tr("O que é preservado?"));
                                    ui.label(tr("O fundo mantém unidades, tags, títulos e contornos. As caixas MOS, ASUO e MSUO conservam as siglas e as bordas. A limpeza retira os realces ativos e a contagem regressiva."));
                                    ui.label(tr("A limpeza retira leituras e realces de ativação. As letras L, LL, H e HH presentes na origem permanecem visíveis, assim como as unidades e as legendas fixas."));
                                    ui.label(tr("Preenchimentos dinâmicos cinza-escuros reconhecidos ficam cinza-claros. Linhas, símbolos, números de etapas e legendas estáticas não são apagados por sua cor."));
                                    ui.label(tr("As proteções automáticas e as proteções de sessões antigas continuam válidas. A pendência selecionada pisca somente na original; a normalizada exibe os pixels de saída."));
                                    ui.label(tr("O inventário e Tags.xlsx mantêm os textos originais e os vínculos inequívocos. Uma associação opcional vazia não autoriza limpeza nem impede exportação."));
                                    ui.label(tr("Aplicar vínculo altera apenas o inventário. Se uma leitura desaparecer após novo reconhecimento, selecione a pendência e use Descartar vínculo sem leitura. Ctrl+Z desfaz."));
                                }
                                ReviewHelp::Rules => {
                                    ui.heading(tr("Regras da estação"));
                                    ui.label(tr("As regras identificam controles da estação que não pertencem ao sinótico. O título, as tags, os contornos e as áreas protegidas são preservados."));
                                    ui.label(tr("Use um texto exato ou um prefixo com asterisco final, uma regra por linha. Confira os candidatos antes de aplicar ao lote."));
                                    if self.flow.step == 2 && self.selection.focus.is_some() {
                                        edit_rules = ui.soft_button(tr("Editar regras da estação")).clicked();
                                    }
                                }
                                ReviewHelp::Diagnostics => self.review_diagnostics(ui),
                            }
                        });
                        let guide = ui.soft_button(tr("Guia de uso")).clicked();
                        let close = ui.soft_button(tr("Fechar")).clicked();
                        (edit_rules, guide, close)
                    });
                if response.inner.0 {
                    self.shell.show_help = false;
                    self.shell.help.review = None;
                    self.open_review_pane(app_review_workspace::Pane::Rules);
                } else if response.inner.1 {
                    self.shell.help.review = None;
                } else if response.inner.2 || response.should_close() {
                    self.shell.show_help = false;
                    self.shell.help.review = None;
                }
            } else {
                show_guide(ctx, &mut self.shell.show_help, &mut self.shell.help);
            }
        }
    }
}

fn show_guide(ctx: &egui::Context, open: &mut bool, state: &mut HelpState) -> Rect {
    state.guide_close = None;
    let available = ctx.content_rect().size();
    let width = (available.x - 64.).clamp(280., 960.);
    let wide = width >= 730.;
    let guide = chapters();
    let focus_search = ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F));
    let response = egui::Modal::new(egui::Id::new("user-help-modal"))
        .frame(egui::Frame::new().fill(palette().panel).corner_radius(14.)
            .stroke(Stroke::new(1_f32, palette().border)).inner_margin(16.))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.label(RichText::new(format!("{} — {}", crate::branding::APP_NAME,
                wording("Guia de uso", "User guide"))).size(21.).strong().color(palette().text));
            ui.label(RichText::new(wording(
                "Do primeiro arquivo à conferência do ZIP. Escolha um assunto ou pesquise no guia completo.",
                "From your first file to checking the ZIP. Choose a topic or search the complete guide."
            )).small().color(palette().muted));
            ui.add_space(6.);
            let mut query_changed = false;
            ui.horizontal(|ui| {
                let label = ui.label(wording("Buscar", "Search"));
                let clear_width = if state.query.is_empty() { 0. } else { 62. };
                let search_width = (ui.available_width() - clear_width - 8.).max(100.);
                let input = ui.soft_input_enabled(true,
                    egui::TextEdit::singleline(&mut state.query)
                        .id_salt("guide-search")
                        .hint_text(wording("OCR, recorte, MOS, Excel…", "OCR, crop, MOS, Excel…"))
                        .char_limit(96).desired_width(search_width)).labelled_by(label.id)
                    .help_on_hover(wording("Busca palavras nos capítulos do guia. Não altera a sessão nem pesquisa no documento de origem.", "Searches the guide chapters. Does not change the session or search the source document."));
                query_changed = input.changed();
                if focus_search { input.request_focus(); }
                if !state.query.is_empty() && ui.soft_small_button(wording("Limpar", "Clear")).clicked() {
                    state.query.clear();
                    query_changed = true;
                    input.request_focus();
                }
            });
            let hits = matching(guide, &state.query);
            if !hits.contains(&state.topic) {
                state.topic = hits.first().copied().unwrap_or(0);
                query_changed = true;
            }
            ui.label(RichText::new(format!("{} / {} {}", hits.len(), guide.len(),
                wording("assuntos", "topics"))).small().color(palette().muted));
            ui.separator();
            // Measure the real header before reserving a bounded body and a
            // separate fixed footer, including the narrow topic picker.
            let height = (available.y - 64. - ui.min_rect().height() - 72.
                - if wide { 0. } else { 44. }).clamp(60., 540.);
            if wide {
                ui.allocate_ui_with_layout(Vec2::new(width, height),
                    egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.);
                        egui::ScrollArea::vertical().id_salt("guide-topics").max_height(height).auto_shrink([false,false]).show(ui, |ui| {
                            for &index in &hits {
                                if ui.soft_selectable_label(state.topic == index, &guide[index].title).clicked() {
                                    state.topic = index;
                                    query_changed = true;
                                }
                            }
                        });
                    });
                    // Separator::vertical takes all available height. Its
                    // unbounded allocation can grow the modal over frames.
                    let (divider, _) = ui.allocate_exact_size(
                        Vec2::new(1., height), egui::Sense::hover());
                    ui.painter().line_segment([divider.center_top(), divider.center_bottom()],
                        Stroke::new(1.0_f32, palette().border));
                    ui.vertical(|ui| {
                        ui.set_width((width - 212.).max(240.));
                        guide_body(ui, guide, &hits, state, height, query_changed);
                    });
                });
            } else {
                if !hits.is_empty() {
                    egui::ComboBox::from_id_salt("guide-topic-picker")
                        .width(ui.available_width()).height(240.)
                        .selected_text(&guide[state.topic].title).soft_show_ui(ui, |ui| {
                            for &index in &hits {
                                if ui.soft_selectable_value(&mut state.topic, index, &guide[index].title).changed() {
                                    query_changed = true;
                                }
                            }
                        }).response.help_on_hover(wording("Escolhe um capítulo entre os resultados da busca no guia.", "Selects a chapter among the guide search results."));
                }
                guide_body(ui, guide, &hits, state, height, query_changed);
            }
            ui.separator();
            let close = ui.soft_add_sized([ui.available_width(), 34.],
                egui::Button::new(wording("Fechar", "Close")));
            state.guide_close = Some((close.rect, ui.clip_rect().intersect(ctx.content_rect())));
            (ui.min_rect(), close.clicked())
        });
    if response.inner.1 || response.should_close() {
        *open = false;
    }
    response.response.rect
}

fn guide_body(
    ui: &mut egui::Ui,
    guide: &[Chapter],
    hits: &[usize],
    state: &HelpState,
    height: f32,
    changed: bool,
) {
    egui::ScrollArea::vertical()
        .id_salt(("guide-body", state.topic))
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let Some(chapter) = guide.get(state.topic).filter(|_| !hits.is_empty()) else {
                ui.label(wording(
                    "Nenhum assunto encontrado. Tente outra palavra ou limpe a busca.",
                    "No topic found. Try another word or clear the search.",
                ));
                return;
            };
            let title = ui.label(
                RichText::new(&chapter.title)
                    .size(18.)
                    .strong()
                    .color(palette().accent),
            );
            let query = folded(&state.query);
            let terms: Vec<_> = query.split_whitespace().collect();
            let mut seek = changed;
            if seek
                && (terms.is_empty()
                    || terms
                        .iter()
                        .all(|term| folded(&chapter.title).contains(term)))
            {
                title.scroll_to_me(Some(egui::Align::Min));
                seek = false;
            }
            for block in &chapter.blocks {
                ui.add_space(6.);
                let text = block.text();
                let response = match block {
                    Block::Heading(_) => {
                        ui.label(RichText::new(text).strong().color(palette().accent))
                    }
                    Block::Paragraph(_) => ui.label(text),
                    Block::Bullet(_) => ui.label(format!("• {text}")),
                    Block::Code(code) => {
                        egui::Frame::new()
                            .fill(palette().subtle)
                            .corner_radius(8.)
                            .inner_margin(8.)
                            .soft_show(ui, |ui| ui.label(RichText::new(code).monospace()))
                            .inner
                    }
                };
                if seek && terms.iter().any(|term| folded(block.text()).contains(term)) {
                    response.scroll_to_me(Some(egui::Align::Min));
                    seek = false;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    struct LanguageGuard(Language);
    impl Drop for LanguageGuard {
        fn drop(&mut self) {
            crate::localization::set_language(self.0);
        }
    }

    #[test]
    fn guide_links_are_readable_and_searchable_without_changing_code() {
        let guide = parse_guide(
            "## [Ajuda](guide.md)\n### [OCR](coverage.md)\n\
             Veja [referência](a.md) e **[exemplo](b.md)**.\n\
             - [Outros arquivos](docs/list.md)\n~~~\n[literal](raw.md)\n~~~",
        );
        let chapter = &guide[0];
        assert_eq!(chapter.title, "Ajuda (guide.md)");
        assert_eq!(chapter.blocks[0].text(), "OCR (coverage.md)");
        assert_eq!(
            chapter.blocks[1].text(),
            "Veja referência (a.md) e exemplo (b.md)."
        );
        assert_eq!(chapter.blocks[2].text(), "Outros arquivos (docs/list.md)");
        assert_eq!(chapter.blocks[3].text(), "[literal](raw.md)");
        assert_eq!(matching(&guide, "referencia a.md"), vec![0]);
    }

    #[test]
    fn shipped_guides_match_controls_and_document_the_fixed_workbook() {
        let pt = include_str!("../docs/GUIA_DE_USO.md");
        let en = include_str!("../docs/USER_GUIDE.md");
        let labels: serde_json::Value =
            serde_json::from_str(include_str!("../assets/i18n-en-US.json")).unwrap();
        for key in [
            "Buscar no documento:",
            "Sugerir recorte",
            "Detectar molduras do lote",
            "Copiar recorte para selecionadas",
            "Voltar à revisão",
            "Retomar preparação",
            "Tentar novamente",
        ] {
            let translated = labels[key].as_str().unwrap();
            assert!(pt.contains(key), "{key}");
            assert!(en.contains(translated), "{translated}");
        }
        for (source, heading) in [(pt, "Revisão e exportação"), (en, "Review and export")] {
            let guide = parse_guide(source);
            assert!(guide.iter().all(|c| !c.searchable.contains("](")));
            assert!(!source.contains("Reanalisar") && !source.contains("Reanalyze"));
            assert!(
                !source.contains("Use Crop display") && !source.contains("Use Recortar display")
            );
            let chapter = guide.iter().find(|c| c.title == heading).unwrap();
            for term in [
                "--inspect",
                "--ocr-reference",
                "--session",
                "--export",
                "1908 × 1032",
                "Tags.xlsx",
                "Ocorrências",
                "normalization_verified",
                "qa_warning_screens",
            ] {
                assert!(
                    chapter.searchable.contains(&folded(term)),
                    "{heading} / {term}"
                );
            }
        }
        assert!(en.contains("fixed Portuguese convention"));
    }

    #[test]
    fn guide_parser_keeps_fenced_headings_and_accent_insensitive_search() {
        let guide = parse_guide("# Manual\r\n\r\n## Sessão\r\nSalve a sessão.\r\n\r\n~~~text\r\n## código, não capítulo\r\n~~~\r\n\r\n## Saída\r\nPNG e Excel.");
        assert_eq!(guide.len(), 2);
        assert!(matches!(&guide[0].blocks[1], Block::Code(code) if code.contains("## código")));
        assert_eq!(matching(&guide, "SESSAO"), vec![0]);
        assert_eq!(matching(&guide, "sai\u{0301}da EXCEL"), vec![1]);
        assert!(matching(&guide, "inexistente").is_empty());
    }

    #[test]
    fn embedded_guides_fit_narrow_and_wide_windows_in_both_languages() {
        let _restore = LanguageGuard(crate::localization::language());
        for language in [Language::Portuguese, Language::English] {
            crate::localization::set_language(language);
            assert!(!chapters().is_empty());
            for size in [Vec2::new(640., 480.), Vec2::new(1360., 860.)] {
                for topic in 0..chapters().len() {
                    let ctx = egui::Context::default();
                    let mut state = HelpState {
                        topic,
                        ..Default::default()
                    };
                    let mut rect = Rect::NOTHING;
                    for _ in 0..3 {
                        let input = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            ..Default::default()
                        };
                        let _ = ctx.run(input, |ctx| {
                            rect = show_guide(ctx, &mut true, &mut state);
                        });
                    }
                    assert!(rect.width() <= size.x && rect.height() <= size.y,
                        "guide overflow language={language:?} topic={topic} size={size:?} rect={rect:?}");
                }
            }
        }
    }

    #[test]
    fn opening_general_guide_forgets_the_previous_review_topic() {
        let ctx = egui::Context::default();
        let (mut app, _out, _work) = regression::app(&ctx);
        app.open_review_help(ReviewHelp::Rules);
        assert!(app.shell.help.review.is_some());
        app.open_user_guide();
        assert!(app.shell.show_help && app.shell.help.review.is_none());
    }

    #[test]
    fn help_shortcuts_close_only_the_guide_and_leave_unhandled_escape_available() {
        let ctx = egui::Context::default();
        let mut open = false;
        let mut state = HelpState::default();
        for (key, expected) in [
            (egui::Key::F1, true),
            (egui::Key::Escape, false),
            (egui::Key::F1, true),
            (egui::Key::F1, false),
        ] {
            if open {
                state.review = Some(ReviewHelp::Diagnostics);
            }
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                handle_shortcuts(ctx, &mut open, &mut state);
                assert_eq!(open, expected);
                assert!(state.review.is_none());
            });
        }
        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: Some(egui::Key::Escape),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            handle_shortcuts(ctx, &mut open, &mut state);
            assert!(ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)));
        });
    }
    #[test]
    fn real_style_guide_close_stays_visible_after_many_frames_and_resizes() {
        let _restore = LanguageGuard(crate::localization::language());
        for language in [Language::Portuguese, Language::English] {
            let ctx = egui::Context::default();
            ctx.set_fonts(ui_kit::embedded_fonts());
            // The production text metrics and spacing expose overflow hidden
            // by Context::default() and its shorter three-frame sizing test.
            let mut style = egui::Style::default();
            style.spacing.item_spacing = Vec2::new(10., 10.);
            style.spacing.button_padding = Vec2::new(13., 9.);
            for (kind, size) in [
                (egui::TextStyle::Body, 15.),
                (egui::TextStyle::Button, 14.),
                (egui::TextStyle::Heading, 26.),
                (egui::TextStyle::Small, 12.),
            ] {
                style
                    .text_styles
                    .insert(kind, egui::FontId::proportional(size));
            }
            ctx.set_style(style);
            let (mut app, _, _) = regression::app(&ctx);
            app.shell.preferences.language = language;
            app.shell.preferences.theme = Theme::Light;
            app.shell.preferences.apply(&ctx);
            app.shell.show_help = true;
            let mut time = 0.;
            for topic in 0..chapters().len() {
                app.shell.help.topic = topic;
                for size in [
                    Vec2::new(1360., 860.),
                    Vec2::new(640., 480.),
                    Vec2::new(1120., 740.),
                    Vec2::new(1360., 860.),
                ] {
                    for frame in 0..24 {
                        time += 1. / 60.;
                        let viewport = Rect::from_min_size(Pos2::ZERO, size);
                        let _ = ctx.run(
                            egui::RawInput {
                                screen_rect: Some(viewport),
                                time: Some(time),
                                max_texture_side: Some(4096),
                                ..Default::default()
                            },
                            |ctx| {
                                app.top(ctx);
                                app.footer(ctx);
                                egui::CentralPanel::default().show(ctx, |_| {});
                                app.help_window(ctx);
                            },
                        );
                        if frame >= 4 {
                            assert!(app.shell.help.guide_close_visible(viewport),
                                "Close outside viewport: lang={language:?} topic={topic} size={size:?} frame={frame} geometry={:?}",
                                app.shell.help.guide_close);
                        }
                    }
                }
            }
        }
    }
}
