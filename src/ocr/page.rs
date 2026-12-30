//! Entry points that bind a page to the active OCR runtime. The serialized
//! page model and its merge logic can be used without accessing OCR assets.
use super::recognition_identity;
use crate::model::{Page, Region, Source, SourceVersion};

impl Page {
    pub fn new(id: usize, label: String, source: Source) -> Self {
        let mut page = Self::from_source(id, label, source);
        page.analysis_recognition = Some(recognition_identity());
        page
    }
    pub fn needs_ocr(&self) -> bool {
        !self.analyzed
            || self.analysis_recognition.as_ref() != Some(&recognition_identity())
            || self.analysis_crop.is_some_and(|crop| crop != self.crop)
            || self.pipeline_version != crate::versions::PAGE_ANALYSIS
            || self
                .source
                .version()
                .ok()
                .is_none_or(|current| self.analysis_source_version != Some(current))
    }

    pub fn apply_ocr_result(
        &mut self,
        regions: Vec<Region>,
        detected_angle: f32,
        source_version: SourceVersion,
    ) {
        let changed_source = self.prepare_changed_source(source_version);
        let conflicts = if changed_source {
            self.replace_changed_ocr_regions(regions)
        } else {
            self.replace_ocr_regions(regions);
            Vec::new()
        };
        if !self.manual_angle || !self.angle.is_finite() {
            self.angle = if detected_angle.is_finite() {
                detected_angle.clamp(-5., 5.)
            } else {
                0.
            };
        }
        self.analyzed = true;
        self.analysis_recognition = Some(recognition_identity());
        self.analysis_source_version = Some(source_version);
        self.analysis_crop = Some(self.crop);
        self.warnings.retain(|w| {
            w.starts_with("DOCX:") || w.starts_with("Raster:") || w.starts_with("PDF:")
        });
        if changed_source {
            self.warnings.push(
                "Origem revalidada: confira recortes e decisões manuais após atualizar o OCR."
                    .into(),
            );
        }
        self.warnings.extend(conflicts);
        if self.regions.is_empty() {
            self.warnings
                .push("OCR não encontrou texto; revise as áreas manualmente.".into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_runtime_bound_pages_can_reuse_an_ocr_result() {
        // Version checks need a real source, but this test never decodes it.
        let source =
            Source::Image(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
        let version = source.version().unwrap();
        let plain = Page::from_source(1, "fixture".into(), source.clone());
        assert!(plain.analysis_recognition.is_none());
        let mut page = Page::new(1, "fixture".into(), source);
        assert_eq!(page.analysis_recognition, Some(recognition_identity()));
        assert!(page.needs_ocr());
        page.apply_ocr_result(Vec::new(), 1.25, version);
        assert!(!page.needs_ocr());
        let mut restored: Page =
            serde_json::from_slice(&serde_json::to_vec(&page).unwrap()).unwrap();
        assert!(!restored.needs_ocr());
        assert_eq!(restored.angle, 1.25);
        restored.analysis_recognition.as_mut().unwrap()[0] ^= 1;
        assert!(restored.needs_ocr());
    }
}
