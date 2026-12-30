//! Shared, bounded session I/O for the GUI and headless inspection.
use crate::model::{Page, Settings, SourceVersion};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Workflow {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval: Option<String>,
    pub step: usize,
    pub reached: usize,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Session {
    pub version: u32,
    pub pages: Vec<Page>,
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Workflow>,
    /// Undo restores this path, but the path is never persisted inside a project.
    #[serde(skip)]
    pub session_path: Option<PathBuf>,
}

pub(crate) const MAX_PAGES: usize = 10_000;
const MAX_SESSION: u64 = 128 * 1024 * 1024;
fn data_is_valid(version: u32, pages: &[Page], settings: &Settings) -> bool {
    (1..=crate::versions::SESSION_SCHEMA).contains(&version)
        && settings.unsharp_radius.is_finite()
        && pages.len() <= MAX_PAGES
        && pages.iter().all(|page| {
            page.crop.valid()
                && page.pixel_cleanups.len() <= 1000
                && page.pixel_cleanups.iter().all(|r| {
                    r.rect.valid()
                        && r.crop.valid()
                        && matches!(
                            r.reason.as_str(),
                            "pixels vermelhos residuais"
                                | "pixels amarelos residuais"
                                | "pixels ciano residuais"
                                | "pixels magenta residuais"
                        )
                })
                // Re-recognition can leave pending links even if no glyph survived.
                && page.readout_links.len() <= 50000
                && page.readout_links.iter().all(|link| {
                    link.value.valid()
                        && link.tag.is_none_or(|r| r.valid())
                        && link.unit.is_none_or(|r| r.valid())
                })
                && page.pipeline_version <= crate::versions::PAGE_ANALYSIS
                && page.regions.len() <= 50000
                && page
                    .regions
                    .iter()
                    .map(|r| r.uid)
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    == page.regions.len()
                && page.angle.is_finite()
                && page.angle.abs() <= 5.
                && page.regions.iter().all(|region| {
                    region.rect.valid()
                        && region.number_bbox.is_none_or(|b| b.valid())
                        && region
                            .confidence
                            .is_none_or(|c| c.is_finite() && (0.0..=1.0).contains(&c))
                })
        })
}

fn session_is_valid(session: &Session) -> bool {
    data_is_valid(session.version, &session.pages, &session.settings)
}

pub(crate) fn load_validated_session(path: &Path) -> Result<Session> {
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= MAX_SESSION,
        "Sessão excede 128 MiB"
    );
    let mut bytes = Vec::new();
    file.take(MAX_SESSION + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_SESSION, "Sessão excede 128 MiB");
    let mut session: Session = serde_json::from_slice(&bytes)?;
    ensure!(session_is_valid(&session), "Sessão inválida/incompatível");
    // Validate the entire project, including deselected pages, before
    // source.version(), thumbnails or the workflow can touch any source.
    ensure!(
        session.pages.iter().all(|page| {
            page.source.session_path_allowed()
                && page
                    .pixel_cleanups
                    .iter()
                    .all(|cleanup| cleanup.source.session_path_allowed())
        }),
        "A sessão contém uma origem de rede ou dispositivo. Use arquivos locais."
    );
    session.settings = session.settings.operational();
    if let Some(workflow) = &mut session.workflow {
        workflow.step = workflow.step.min(3);
        workflow.reached = workflow.reached.min(3);
    }
    let mut versions: HashMap<PathBuf, Option<SourceVersion>> = HashMap::new();
    for (id, page) in session.pages.iter_mut().enumerate() {
        page.id = id;
        page.normalize_loaded_session();
        let current = versions
            .entry(page.source.path().clone())
            .or_insert_with(|| page.source.version().ok());
        if current.is_none() {
            page.analyzed = false;
            page.source_warning_once(
                "Arquivo de origem indisponível. Restaure a origem e refaça a análise.",
            );
        } else if page.analyzed && *current != page.analysis_source_version {
            page.analyzed = false;
            page.source_warning_once(
                "Arquivo de origem alterado: execute o OCR e confira a revisão.",
            );
        }
    }
    Ok(session)
}

pub(crate) fn write_session_file(path: &Path, pages: &[Page], settings: &Settings) -> Result<()> {
    write_session_with_workflow(path, pages, settings, None)
}
pub(crate) fn write_session_with_workflow(
    path: &Path,
    pages: &[Page],
    settings: &Settings,
    workflow: Option<Workflow>,
) -> Result<()> {
    let settings = settings.operational();
    let mut normalized = pages.to_vec();
    for page in &mut normalized {
        page.apply_operational_policy();
        // Earlier sessions stored the OCR settings, including local paths.
        // Do not copy those bytes or certify old analysis with a new digest.
        if page
            .analysis_recognition
            .as_ref()
            .is_some_and(|id| id.len() != 32)
        {
            page.analysis_recognition = None;
        }
    }
    let pages = normalized.as_slice();
    let settings = &settings;
    ensure!(
        data_is_valid(crate::versions::SESSION_SCHEMA, pages, settings),
        "Sessão inválida ou excede os limites de páginas/regiões"
    );
    #[derive(Serialize)]
    struct SavedSession<'a> {
        version: u32,
        pages: &'a [Page],
        settings: &'a Settings,
        #[serde(skip_serializing_if = "Option::is_none")]
        workflow: Option<Workflow>,
    }
    let temporary = crate::preferences::unique_temp_path(path);
    publish_session(
        path,
        &temporary,
        &SavedSession {
            version: crate::versions::SESSION_SCHEMA,
            pages,
            settings,
            workflow,
        },
    )
}

fn publish_session(path: &Path, temporary: &Path, data: &impl Serialize) -> Result<()> {
    // A create_new collision belongs to someone else. Only clean up a file
    // this invocation actually created, including after a failed rename.
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)?;
    let result = (|| -> Result<()> {
        let mut output = BufWriter::new(file);
        serde_json::to_writer_pretty(
            crate::bounded_io::LimitedWriter::new(&mut output, MAX_SESSION),
            data,
        )?;
        output.flush()?;
        output.get_ref().sync_all()?;
        drop(output);
        fs::rename(temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxN, Kind, Region, Source};

    #[test]
    fn session_creation_collision_preserves_the_unowned_temporary() {
        let target = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("session-collision.pivision"),
        );
        let temporary = crate::preferences::unique_temp_path(&target);
        File::create_new(&temporary)
            .unwrap()
            .write_all(b"other")
            .unwrap();
        assert!(publish_session(&target, &temporary, &()).is_err());
        assert_eq!(fs::read(&temporary).unwrap(), b"other");
        assert!(!target.exists());
        fs::remove_file(temporary).unwrap();
    }

    #[test]
    fn session_rejects_unsafe_pages_before_checking_any_source_version() {
        let path = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("source-preflight.pivision"),
        );
        let mut first = Page::new(0, "first".into(), Source::Image("unused.png".into()));
        // A valid local file would be read if the loader checked pages one by one.
        first.source = Source::Image(path.clone());
        first.selected = true;
        let mut second = first.clone();
        second.id = 1;
        second.selected = false;
        second.source = Source::Pdf {
            path: r"\\.\NUL".into(),
            page: 0,
        };
        write_session_file(&path, &[first, second], &Settings::default()).unwrap();
        let before = crate::model::source_revision::read_bytes();
        let result = load_validated_session(&path);
        fs::remove_file(path).unwrap();
        assert_eq!(crate::model::source_revision::read_bytes(), before);
        assert!(result.is_err_and(|err| err.to_string().contains("origem de rede ou dispositivo")));
    }

    #[test]
    fn session_checks_embedded_cleanup_sources_too() {
        let path = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("cleanup-preflight.pivision"),
        );
        let mut page = Page::new(0, "page".into(), Source::Image("unused.png".into()));
        page.pixel_cleanups.push(crate::model::PixelCleanup {
            component: None,
            keep: true,
            rect: page.crop,
            reason: "pixels ciano residuais".into(),
            source: Source::Image(r"\\server\share\image.png".into()),
            version: serde_json::from_value(serde_json::json!({"length":1})).unwrap(),
            crop: page.crop,
        });
        write_session_file(&path, &[page], &Settings::default()).unwrap();
        let result = load_validated_session(&path);
        fs::remove_file(path).unwrap();
        assert!(result.is_err_and(|err| err.to_string().contains("origem de rede ou dispositivo")));
    }

    #[test]
    fn resaving_session_discards_legacy_recognition_paths_and_retains_digests() {
        let path = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("recognition.pivision"),
        );
        let mut legacy = Page::new(0, "legacy".into(), Source::Image("unused.png".into()));
        legacy.analysis_recognition =
            Some(br#"{"models":"private-models","options":"local-settings"}"#.to_vec());
        let mut current = legacy.clone();
        current.id = 1;
        current.analysis_recognition = Some(vec![7; 32]);
        write_session_file(&path, &[legacy, current], &Settings::default()).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        fs::remove_file(path).unwrap();
        assert!(saved["pages"][0].get("analysis_recognition").is_none());
        assert_eq!(
            saved["pages"][1]["analysis_recognition"],
            serde_json::json!(vec![7; 32])
        );
    }

    #[test]
    fn saving_rejects_unloadable_sessions_and_preserves_the_previous_file() {
        let path = std::env::temp_dir().join(format!(
            "hmi-bounded-session-{}.pivision",
            std::process::id()
        ));
        let page = Page::new(0, "screen".into(), Source::Image("unused.png".into()));
        let settings = Settings::default();
        write_session_file(&path, std::slice::from_ref(&page), &settings).unwrap();
        let previous = fs::read(&path).unwrap();
        assert!(write_session_file(&path, &vec![page.clone(); MAX_PAGES + 1], &settings).is_err());
        let mut invalid = page;
        invalid.angle = 6.;
        assert!(write_session_file(&path, &[invalid], &settings).is_err());
        let mut non_finite = settings.clone();
        non_finite.unsharp_radius = f32::NAN;
        assert!(write_session_file(&path, &[], &non_finite).is_err());
        assert_eq!(fs::read(&path).unwrap(), previous);
        assert_eq!(load_validated_session(&path).unwrap().pages.len(), 1);
        fs::remove_file(path).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_save_keeps_the_existing_project_and_removes_the_temporary_file() {
        use std::os::windows::fs::OpenOptionsExt;
        let directory = std::env::temp_dir().join(format!(
            "hmi-locked-session-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let project = directory.join("project.pivision");
        let page = Page::new(0, "original".into(), Source::Image("unused.png".into()));
        write_session_file(&project, std::slice::from_ref(&page), &Settings::default()).unwrap();
        let previous = fs::read(&project).unwrap();
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&project)
            .unwrap();
        assert!(write_session_file(&project, &[], &Settings::default()).is_err());
        drop(locked);
        assert_eq!(fs::read(&project).unwrap(), previous);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_file(project).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn validation_rejects_incompatible_versions_and_invalid_numeric_geometry() {
        let mut page = Page::new(9, "screen".into(), Source::Image("absent.png".into()));
        page.regions.push(Region {
            rect: BoxN::default(),
            number_bbox: None,
            kind: Kind::Value,
            text: "28".into(),
            manual: true,
            remove: true,
            numeric_only: true,
            confidence: Some(0.9),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let mut session = Session {
            version: crate::versions::SESSION_SCHEMA,
            pages: vec![page],
            settings: Settings::default(),
            workflow: None,
            session_path: None,
        };
        assert!(session_is_valid(&session));
        session.version = crate::versions::SESSION_SCHEMA + 1;
        assert!(!session_is_valid(&session));
        session.version = crate::versions::SESSION_SCHEMA;
        session.pages[0].regions[0].confidence = Some(1.5);
        assert!(!session_is_valid(&session));
        session.pages[0].regions[0].confidence = None;
        session.pages[0].regions[0].number_bbox = Some(BoxN {
            x: -0.1,
            ..BoxN::default()
        });
        assert!(!session_is_valid(&session));
    }

    #[test]
    fn reopening_a_session_never_duplicates_source_warnings() {
        let path = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("warning-cycle.pivision"),
        );
        let file = crate::preferences::unique_temp_path(&path);
        std::fs::write(&file, b"old").unwrap();
        let mut changed = Page::new(0, "changed".into(), Source::Image(file.clone()));
        changed.analyzed = true;
        let changed_warning = "Arquivo de origem alterado: execute o OCR e confira a revisão.";
        changed.warnings = vec![changed_warning.into(); 2];
        std::fs::write(&file, b"new source").unwrap();
        let mut missing = Page::new(
            1,
            "missing".into(),
            Source::Image(crate::preferences::unique_temp_path(&path)),
        );
        missing.analyzed = true;
        let unknown =
            "Sessão sem identificação da origem analisada: o OCR será validado novamente.";
        let unavailable = "Arquivo de origem indisponível. Restaure a origem e refaça a análise.";
        missing.warnings = vec![unknown.into(), unavailable.into(), "other".into()];
        let mut pages = vec![changed, missing];
        for _ in 0..2 {
            write_session_file(&path, &pages, &Settings::default()).unwrap();
            pages = load_validated_session(&path).unwrap().pages;
            assert_eq!(pages[0].warnings, [changed_warning]);
            assert_eq!(pages[1].warnings, [unknown, unavailable, "other"]);
            assert!(!pages[0].analyzed && !pages[1].analyzed);
        }
        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn save_load_keeps_manual_decisions_and_invalidates_replaced_source() {
        let directory = std::env::temp_dir().join(format!(
            "hmi-session-audit-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let source = directory.join("source.dat");
        fs::write(&source, b"original").unwrap();
        let mut page = Page::new(99, "screen".into(), Source::Image(source.clone()));
        page.analyzed = true;
        page.selected = true;
        page.analysis_source_version = Some(page.source.version().unwrap());
        let project = directory.join("project.pivision");
        write_session_file(&project, std::slice::from_ref(&page), &Settings::default()).unwrap();
        let loaded = load_validated_session(&project).unwrap();
        assert_eq!(loaded.pages[0].id, 0);
        assert!(loaded.pages[0].analyzed && loaded.pages[0].selected);
        fs::write(&source, b"replacement with a different revision").unwrap();
        let changed = load_validated_session(&project).unwrap();
        assert!(!changed.pages[0].analyzed);
        assert!(changed.pages[0].needs_ocr());
        fs::remove_file(project).unwrap();
        fs::remove_file(source).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn operational_session_keeps_analysis_pending_units_and_the_fourth_workflow_step() {
        let project = std::env::temp_dir().join(format!(
            "hmi-pending-policy-{}.pivision",
            std::process::id()
        ));
        let mut page = Page::new(0, "analysis".into(), Source::Image("unused.png".into()));
        let pending: Region = serde_json::from_value(serde_json::json!({
            "text":"M*", "kind":"Status", "rect":{"x":0.2,"y":0.2,"w":0.1,"h":0.1},
            "manual":true, "remove":false, "removal_requested":true,
            "review_choice":"Pending", "independently_confirmed":true, "confidence":0.99
        }))
        .unwrap();
        let mut unit = pending.clone();
        unit.uid = crate::model::new_region_id();
        unit.kind = Kind::Unit;
        unit.text = "%".into();
        unit.manual = false;
        unit.remove = true;
        unit.review_choice = Some(crate::model::ReviewChoice::Remove);
        let pending_uid = pending.uid;
        let unit_uid = unit.uid;
        page.regions = vec![pending, unit];
        let settings = Settings {
            remove_units: true,
            remove_values: false,
            remove_dynamic_status: false,
            ..Settings::default()
        };
        write_session_with_workflow(
            &project,
            &[page],
            &settings,
            Some(Workflow {
                approval: None,
                step: 3,
                reached: 3,
            }),
        )
        .unwrap();
        let loaded = load_validated_session(&project).unwrap();
        let regions = &loaded.pages[0].regions;
        assert_eq!(regions[0].uid, pending_uid);
        assert_eq!(
            regions[0].review_choice,
            Some(crate::model::ReviewChoice::Pending)
        );
        assert!(!regions[0].remove);
        assert!(crate::review::issue(&loaded.pages[0], 0).is_some());
        assert_eq!(regions[1].uid, unit_uid);
        assert_eq!(
            regions[1].review_choice,
            Some(crate::model::ReviewChoice::Keep)
        );
        assert!(!regions[1].manual && !regions[1].remove && !regions[1].removal_requested);
        assert!(!loaded.settings.remove_units);
        assert!(loaded.settings.remove_values && loaded.settings.remove_dynamic_status);
        assert_eq!(loaded.workflow.as_ref().unwrap().step, 3);
        assert_eq!(loaded.workflow.as_ref().unwrap().reached, 3);
        fs::remove_file(project).unwrap();
    }
}
