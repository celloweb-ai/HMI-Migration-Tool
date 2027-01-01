//! Shared, bounded session I/O for the GUI and headless inspection.
use crate::model::{Page, Settings, SourceVersion};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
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
                                | "pixels verdes residuais"
                                | "pixels azuis residuais"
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

/// Hash the exact serialized revision, before any migration or OCR refresh.
pub(crate) type DiskRevision = [u8; 32];

#[derive(Debug)]
pub(crate) struct SaveConflict;
impl std::fmt::Display for SaveConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("O arquivo da sessão foi alterado ou está em uso.")
    }
}
impl std::error::Error for SaveConflict {}

fn check_source_paths(pages: &[Page]) -> Result<()> {
    ensure!(
        pages.iter().all(|page| {
            page.source.session_path_allowed()
                && page
                    .pixel_cleanups
                    .iter()
                    .all(|cleanup| cleanup.source.session_path_allowed())
        }),
        "A sessão contém uma origem de rede ou dispositivo. Use arquivos locais."
    );
    Ok(())
}

pub(crate) fn load_validated_session(path: &Path) -> Result<Session> {
    load_session_revision(path).map(|(session, _)| session)
}

pub(crate) fn load_session_revision(path: &Path) -> Result<(Session, DiskRevision)> {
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
    check_source_paths(&session.pages)?;
    let revision = Sha256::digest(&bytes).into();
    drop(bytes);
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
    Ok((session, revision))
}

pub(crate) fn disk_revision(path: &Path) -> Result<Option<DiskRevision>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let mut digest = Sha256::new();
    let length = std::io::copy(&mut file.take(MAX_SESSION + 1), &mut digest)?;
    ensure!(length <= MAX_SESSION, "Sessão excede 128 MiB");
    Ok(Some(digest.finalize().into()))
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
    save_session_revision(path, pages, settings, workflow, disk_revision(path)?)?;
    Ok(())
}

pub(crate) fn save_session_revision(
    path: &Path,
    pages: &[Page],
    settings: &Settings,
    workflow: Option<Workflow>,
    expected: Option<DiskRevision>,
) -> Result<DiskRevision> {
    check_source_paths(pages)?;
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
        expected,
    )
}

/// A stable sibling, independent of the target's file ID across replacements.
/// Windows removes this lock on close, including after a process crash.
pub(crate) fn lock_destination(path: &Path) -> Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;
        let mut name = path.as_os_str().to_os_string();
        name.push(".lock");
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(name)
        {
            Ok(lock) => Ok(lock),
            Err(err)
                if err.kind() == std::io::ErrorKind::AlreadyExists
                    || err.raw_os_error() == Some(32) =>
            {
                Err(SaveConflict.into())
            }
            Err(err) => Err(err.into()),
        }
    }
    #[cfg(not(windows))]
    {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let lock = File::open(parent)?;
        lock.try_lock().map_err(|_| SaveConflict)?;
        Ok(lock)
    }
}

fn publish_session(
    path: &Path,
    temporary: &Path,
    data: &impl Serialize,
    expected: Option<DiskRevision>,
) -> Result<DiskRevision> {
    // A create_new collision belongs to someone else. Only clean up a file
    // this invocation actually created, including after a failed rename.
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)?;
    let result = (|| -> Result<DiskRevision> {
        let mut output = BufWriter::new(file);
        serde_json::to_writer_pretty(
            crate::bounded_io::LimitedWriter::new(&mut output, MAX_SESSION),
            data,
        )?;
        output.flush()?;
        output.get_ref().sync_all()?;
        drop(output);
        let revision = disk_revision(temporary)?.ok_or(SaveConflict)?;
        let _lock = lock_destination(path)?;
        ensure!(disk_revision(path)? == expected, SaveConflict);
        fs::rename(temporary, path)?;
        Ok(revision)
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

    #[cfg(windows)]
    #[test]
    fn session_approval_survives_windows_import_and_a_new_process() -> Result<()> {
        const CHILD: &str = "HMI_TEST_APPROVED_SESSION_CHILD";
        if let Some(directory) = std::env::var_os(CHILD) {
            let directory = PathBuf::from(directory);
            // Deliberately invalidate the process caches but leave the models,
            // files and review unchanged.
            crate::privacy::configure(true);
            crate::cli::export_session(
                &directory.join("review.pivision"),
                &directory.join("out.zip"),
            )?;
            return Ok(());
        }
        let root =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("session-approval"));
        fs::create_dir(&root)?;
        let source = root.join("display.png");
        let session = root.join("review.pivision");
        image::RgbImage::from_pixel(400, 300, image::Rgb([191; 3])).save(&source)?;
        let mut pages = crate::ingest::import(&source, 0)?;
        let page = &mut pages[0];
        page.selected = true;
        assert!(page.confirm_crop());
        page.apply_ocr_result(Vec::new(), 0., page.source.version()?);
        let settings = Settings::default().operational();
        let frame = crate::processing::render_final(&image::open(&source)?, page, &settings);
        page.preview_pixels = Some(crate::export::pixel_proof(&frame.image));
        let approved = crate::export::review_configuration(&pages, &settings);
        write_session_with_workflow(
            &session,
            &pages,
            &settings,
            Some(Workflow {
                step: 3,
                reached: 3,
                approval: Some(approved.clone()),
            }),
        )?;
        let reopened = load_validated_session(&session)?;
        assert_eq!(
            crate::export::review_configuration(&reopened.pages, &reopened.settings),
            approved
        );
        let output = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "session::tests::session_approval_survives_windows_import_and_a_new_process",
            ])
            .env(CHILD, &root)
            .output()?;
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(root.join("out.zip").is_file());
        pages[0].crop.w = 0.5;
        assert_ne!(
            crate::export::review_configuration(&pages, &settings),
            approved
        );
        fs::write(&source, b"source changed")?;
        assert!(crate::cli::export_session(&session, &root.join("stale.zip")).is_err());
        assert!(!root.join("stale.zip").exists());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn concurrent_edits_preserve_the_first_writer_and_allow_a_new_copy() {
        let original = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("session-editor.pivision"),
        );
        let copy = crate::preferences::unique_temp_path(&original);
        let page = Page::new(0, "before".into(), Source::Image("unused.png".into()));
        let settings = Settings::default();
        let saved = save_session_revision(&original, &[page], &settings, None, None).unwrap();
        let (mut a, initial) = load_session_revision(&original).unwrap();
        let (mut b, other) = load_session_revision(&original).unwrap();
        assert_eq!(initial, saved);
        assert_eq!(other, initial);
        a.pages[0].label = "A".into();
        b.pages[0].label = "B".into();
        let newer =
            save_session_revision(&original, &a.pages, &settings, None, Some(initial)).unwrap();
        assert_ne!(newer, initial);
        let err =
            save_session_revision(&original, &b.pages, &settings, None, Some(other)).unwrap_err();
        assert!(err.is::<SaveConflict>());
        assert_eq!(disk_revision(&original).unwrap(), Some(newer));
        assert_eq!(
            load_validated_session(&original).unwrap().pages[0].label,
            "A"
        );
        assert!(save_session_revision(&original, &b.pages, &settings, None, None).is_err());
        save_session_revision(&copy, &b.pages, &settings, None, None).unwrap();
        assert_eq!(load_validated_session(&copy).unwrap().pages[0].label, "B");
        fs::remove_file(&original).unwrap();
        assert!(
            save_session_revision(&original, &a.pages, &settings, None, Some(newer))
                .unwrap_err()
                .is::<SaveConflict>()
        );
        assert!(!original.exists());
        fs::remove_file(copy).unwrap();
    }

    #[test]
    fn publishing_a_session_holds_a_short_exclusive_lock() {
        let path = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("editor-lock.pivision"),
        );
        let lock = lock_destination(&path).unwrap();
        assert!(lock_destination(&path).is_err());
        drop(lock);
        drop(lock_destination(&path).unwrap());
    }

    fn verify_rejected_sources(path: &Path, pages: &[Page]) {
        let settings = Settings::default();
        fs::write(path, b"original").unwrap();
        let err = write_session_file(path, pages, &settings).unwrap_err();
        assert!(err.to_string().contains("origem de rede ou dispositivo"));
        assert_eq!(fs::read(path).unwrap(), b"original");
        // Exercise the independent load guard on a legacy file that predates
        // the write-side preflight.
        fs::write(
            path,
            serde_json::to_vec(&serde_json::json!({
                "version": crate::versions::SESSION_SCHEMA,
                "pages": pages,
                "settings": settings,
            }))
            .unwrap(),
        )
        .unwrap();
    }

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
        assert!(publish_session(&target, &temporary, &(), None).is_err());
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
        verify_rejected_sources(&path, &[first, second]);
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
        verify_rejected_sources(&path, &[page]);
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
    #[test]
    fn unavailable_source_quarantines_review_without_destroying_saved_decisions() {
        use crate::model::{BoxN, Kind, PixelCleanup, Region, ReviewChoice};
        let directory =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("session-quarantine"));
        fs::create_dir(&directory).unwrap();
        let source = directory.join("source.dat");
        let parked = directory.join("parked.dat");
        fs::write(&source, b"unchanged source").unwrap();
        let mut page = Page::new(0, "screen".into(), Source::Image(source.clone()));
        page.analyzed = true;
        let version = page.source.version().unwrap();
        page.analysis_source_version = Some(version);
        page.analysis_crop = Some(page.crop);
        page.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: "STATIC".into(),
            rect: BoxN::default(),
            manual: true,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: false,
            removal_requested: false,
            review_choice: Some(ReviewChoice::Keep),
        });
        page.pixel_cleanups.push(PixelCleanup {
            component: Some([7; 32]),
            keep: true,
            rect: page.crop,
            reason: "pixels magenta residuais".into(),
            source: page.source.clone(),
            version,
            crop: page.crop,
        });
        page.readout_links.push(crate::review::ReadoutLink {
            role: crate::review::ReadoutRole::Pv,
            value: page.crop,
            value_uid: None,
            tag_uid: None,
            unit_uid: None,
            tag: None,
            unit: None,
        });
        let project = directory.join("session.pivision");
        write_session_file(&project, &[page], &Settings::default()).unwrap();
        let initial = load_validated_session(&project).unwrap().pages.remove(0);
        fs::rename(&source, &parked).unwrap();
        let unavailable = load_validated_session(&project).unwrap().pages.remove(0);
        assert!(unavailable.needs_ocr());
        write_session_file(&project, &[unavailable], &Settings::default()).unwrap();
        let unavailable = load_validated_session(&project).unwrap().pages.remove(0);
        assert!(unavailable.needs_ocr());
        assert_eq!(unavailable.regions, initial.regions);
        assert_eq!(unavailable.readout_links, initial.readout_links);
        assert_eq!(unavailable.pixel_cleanups, initial.pixel_cleanups);
        fs::rename(&parked, &source).unwrap();
        let mut restored = load_validated_session(&project).unwrap().pages.remove(0);
        assert_eq!(restored.source.version().unwrap(), version);
        assert!(!restored.prepare_changed_source(version));
        assert_eq!(restored.readout_links, initial.readout_links);
        assert_eq!(restored.pixel_cleanups, initial.pixel_cleanups);
        assert!(
            restored.needs_ocr(),
            "Missing-source quarantine never certifies analysis"
        );
        fs::write(&source, b"materially different source").unwrap();
        assert!(restored.prepare_changed_source(restored.source.version().unwrap()));
        assert!(restored.pixel_cleanups.is_empty() && restored.readout_links.is_empty());
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn green_and_blue_component_receipts_roundtrip_without_changing_wire_format() {
        let directory =
            crate::preferences::unique_temp_path(&std::env::temp_dir().join("six-color-session"));
        fs::create_dir(&directory).unwrap();
        let file = directory.join("source.dat");
        fs::write(&file, b"source").unwrap();
        let mut page = Page::new(0, "screen".into(), Source::Image(file));
        for (reason, keep) in [
            ("pixels verdes residuais", true),
            ("pixels azuis residuais", false),
        ] {
            page.pixel_cleanups.push(crate::model::PixelCleanup {
                component: Some([17; 32]),
                keep,
                rect: page.crop,
                reason: reason.into(),
                source: page.source.clone(),
                version: page.source.version().unwrap(),
                crop: page.crop,
            });
        }
        let path = directory.join("project.pivision");
        write_session_file(&path, std::slice::from_ref(&page), &Settings::default()).unwrap();
        let actual = load_validated_session(&path).unwrap();
        assert_eq!(actual.pages[0].pixel_cleanups, page.pixel_cleanups);
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(saved["pages"][0]["pixel_cleanups"][0]["component"].is_array());
        assert_eq!(saved["pages"][0]["pixel_cleanups"][0]["keep"], true);
        assert!(saved["pages"][0].get("static_color_reviews").is_none());
        fs::remove_dir_all(directory).unwrap();
    }
}
