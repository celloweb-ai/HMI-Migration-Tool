//! Shared, bounded session I/O for the GUI and headless inspection.
use crate::model::{Page, Settings, SourceVersion, PIPELINE_VERSION};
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
    (1..=PIPELINE_VERSION).contains(&version)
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
                && page.pipeline_version <= PIPELINE_VERSION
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
            page.warnings.push(
                "Arquivo de origem indisponível. Restaure a origem e refaça a análise.".into(),
            );
        } else if page.analyzed && *current != page.analysis_source_version {
            page.analyzed = false;
            page.warnings
                .push("Arquivo de origem alterado: execute o OCR e confira a revisão.".into());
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
    }
    let pages = normalized.as_slice();
    let settings = &settings;
    ensure!(
        data_is_valid(PIPELINE_VERSION, pages, settings),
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
    let result = (|| -> Result<()> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let mut output = BufWriter::new(file);
        serde_json::to_writer_pretty(
            crate::bounded_io::LimitedWriter::new(&mut output, MAX_SESSION),
            &SavedSession {
                version: PIPELINE_VERSION,
                pages,
                settings,
                workflow,
            },
        )?;
        output.flush()?;
        output.get_ref().sync_all()?;
        drop(output);
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxN, Kind, Region, Source};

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
            version: PIPELINE_VERSION,
            pages: vec![page],
            settings: Settings::default(),
            workflow: None,
            session_path: None,
        };
        assert!(session_is_valid(&session));
        session.version = PIPELINE_VERSION + 1;
        assert!(!session_is_valid(&session));
        session.version = PIPELINE_VERSION;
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
