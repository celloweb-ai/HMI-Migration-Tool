use super::*;
use crate::model::DocxTransform;

fn figure(member: &str, attributes: &str) -> String {
    format!("<p><pic><blip embed=\"{member}\"/>{attributes}</pic></p>")
}

fn document(path: &Path, body: &str, first: u8) {
    use std::io::Write;
    let file = File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("word/_rels/document.xml.rels", options)
        .unwrap();
    zip.write_all(br#"<Relationships><Relationship Id="a" Target="media/a.png"/><Relationship Id="b" Target="media/b.png"/></Relationships>"#).unwrap();
    zip.start_file("word/document.xml", options).unwrap();
    zip.write_all(format!("<document><body>{body}</body></document>").as_bytes())
        .unwrap();
    for (name, base) in [("a", first), ("b", 170u8)] {
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::from_fn(3, 2, |x, y| {
            image::Rgb([base.saturating_add(x as u8 * 40), 10 + y as u8 * 20, 20])
        })
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
        zip.start_file(format!("word/media/{name}.png"), options)
            .unwrap();
        zip.write_all(png.get_ref()).unwrap();
    }
    zip.finish().unwrap();
}

fn path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "hmi-docx-structure-{name}-{}.docx",
        std::process::id()
    ))
}

fn rejection(source: &Source) -> String {
    let error = load_native(source).unwrap_err();
    let text = format!("{error:#}");
    assert!(text.contains("DOCX") && text.contains("Importe o documento novamente"));
    text
}

// Cache lifecycle tests use an independent instance of the same service used
// by the process-wide production cache, so unrelated tests cannot evict their
// entries or change their per-path parse counters.
fn load_checked(cache: &docx_source::SourceCache, source: &Source) -> Result<DynamicImage> {
    let Source::Docx {
        path,
        member,
        occurrence,
        transform,
    } = source
    else {
        unreachable!("DOCX fixture expected");
    };
    docx_source::with_cache(cache, path, member, *occurrence, *transform, |archive| {
        let bytes = member_bytes(archive, member)?;
        docx::apply(
            decode(ImageReader::new(Cursor::new(bytes)).with_guessed_format()?)?,
            *transform,
        )
    })
}

#[test]
fn changed_docx_crop_flip_or_rotation_cannot_reuse_a_saved_occurrence() {
    for (name, attributes) in [
        ("crop", "<srcRect l=\"50000\"/>"),
        ("flip", "<xfrm flipH=\"1\"/>"),
        ("rotation", "<xfrm rot=\"5400000\"/>"),
    ] {
        let path = path(name);
        document(&path, &figure("a", ""), 0);
        let mut old = import(&path, 0).unwrap().remove(0);
        old.confirm_crop();
        let version = old.source.version().unwrap();
        old.apply_ocr_result(Vec::new(), 0., version);
        assert!(old.crop_confirmed() && !old.needs_ocr());
        let original = load_native(&old.source).unwrap().to_rgb8();
        document(&path, &figure("a", attributes), 0);
        assert!(!old.crop_confirmed() && old.needs_ocr());
        rejection(&old.source);
        let fresh = import(&path, 0).unwrap().remove(0);
        let current = load_native(&fresh.source).unwrap().to_rgb8();
        assert_ne!(original, current, "{name}: the source really changed");
        rejection(&old.source);
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn replaced_media_order_or_removed_occurrences_require_reimport() {
    for name in ["media", "order", "removed", "repeated-transform"] {
        let path = path(name);
        let original = if name == "repeated-transform" {
            figure("a", "") + &figure("a", "<xfrm flipH=\"1\"/>")
        } else {
            figure("a", "") + &figure("b", "")
        };
        document(&path, &original, 0);
        let old = import(&path, 0).unwrap();
        let changed = match name {
            "media" => figure("b", "") + &figure("b", ""),
            "order" => figure("b", "") + &figure("a", ""),
            "removed" => figure("a", ""),
            _ => figure("a", "<xfrm flipH=\"1\"/>") + &figure("a", ""),
        };
        document(&path, &changed, 0);
        let index = usize::from(name == "removed");
        rejection(&old[index].source);
        for fresh in import(&path, 0).unwrap() {
            assert!(load_native(&fresh.source).is_ok());
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn unchanged_docx_layout_reuses_metadata_but_new_media_invalidates_review() {
    let cache = docx_source::SourceCache::default();
    let path = path("cache-and-media");
    let body = figure("a", "");
    document(&path, &body, 0);
    let mut page = import(&path, 0).unwrap().remove(0);
    page.confirm_crop();
    page.apply_ocr_result(Vec::new(), 0., page.source.version().unwrap());
    let expected = load_checked(&cache, &page.source).unwrap().to_rgb8();
    for _ in 0..8 {
        assert_eq!(
            load_checked(&cache, &page.source).unwrap().to_rgb8(),
            expected
        );
    }
    // Import canonicalizes the source path. On Windows its verbatim prefix may
    // differ from the spelling returned by temp_dir(), which is not this key.
    assert_eq!(cache.usage().0, 1);
    assert_eq!(cache.parse_count(page.source.path()), 1);
    document(&path, &body, 100);
    assert!(!page.crop_confirmed() && page.needs_ocr());
    let changed = load_checked(&cache, &page.source).unwrap().to_rgb8();
    assert_ne!(changed, expected);
    assert_eq!(changed.get_pixel(0, 0).0, [100, 10, 20]);
    for _ in 0..8 {
        assert_eq!(
            load_checked(&cache, &page.source).unwrap().to_rgb8(),
            changed
        );
    }
    assert_eq!(cache.parse_count(page.source.path()), 2);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn legacy_docx_sources_keep_unique_bindings_and_reject_missing_or_ambiguous_ones() {
    let path = path("legacy");
    document(
        &path,
        &(figure("a", "") + &figure("a", "<xfrm flipH=\"1\"/>")),
        0,
    );
    let mut legacy = import(&path, 0).unwrap().remove(1).source;
    if let Source::Docx { occurrence, .. } = &mut legacy {
        *occurrence = None;
    }
    assert_eq!(
        load_native(&legacy).unwrap().to_rgb8().get_pixel(0, 0).0,
        [80, 10, 20]
    );
    document(&path, &figure("a", ""), 0);
    rejection(&legacy);
    document(
        &path,
        &(figure("a", "<xfrm flipH=\"1\"/>") + &figure("a", "<xfrm flipH=\"1\"/>")),
        0,
    );
    assert!(rejection(&legacy).contains("sessão DOCX antiga"));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn repeated_rejections_reuse_only_the_current_verified_layout() {
    let cache = docx_source::SourceCache::default();
    let path = path("rejected-cache");
    document(&path, &figure("a", ""), 0);
    let old = import(&path, 0).unwrap().remove(0);
    document(&path, &figure("a", "<xfrm flipH=\"1\"/>"), 0);
    for _ in 0..8 {
        let error = load_checked(&cache, &old.source).unwrap_err();
        assert!(format!("{error:#}").contains("Importe o documento novamente"));
    }
    assert_eq!(cache.usage().0, 1);
    let fresh = import(&path, 0).unwrap().remove(0);
    assert_eq!(
        load_checked(&cache, &fresh.source)
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0,
        [80, 10, 20],
        "A rejected saved source must cache the current layout, not its old transform"
    );
    assert_eq!(cache.parse_count(old.source.path()), 1);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn docx_layout_cache_is_bounded_and_cleared_by_its_owner() {
    let cache = docx_source::SourceCache::default();
    let mut paths = Vec::new();
    for i in 0..12 {
        let path = path(&format!("budget-{i}"));
        document(&path, &figure("a", ""), 0);
        let page = import(&path, 0).unwrap().remove(0);
        load_checked(&cache, &page.source).unwrap();
        let (entries, bytes) = cache.usage();
        assert!(entries <= 8 && bytes <= 16 * 1024 * 1024);
        paths.push(path);
    }
    assert_eq!(cache.usage().0, 8);
    cache.clear();
    assert_eq!(cache.usage(), (0, 0));
    for path in paths {
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn docx_changed_during_media_loading_is_not_returned_or_cached() {
    let cache = docx_source::SourceCache::default();
    let path = path("changed-during-read");
    document(&path, &figure("a", ""), 0);
    let error = docx_source::with_cache(
        &cache,
        &path,
        "word/media/a.png",
        Some(0),
        DocxTransform::default(),
        |archive| {
            member_bytes(archive, "word/media/a.png")?;
            document(&path, &figure("a", "<xfrm flipH=\"1\"/>"), 0);
            Ok(())
        },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("mudou durante o carregamento"));
    assert_eq!(cache.usage(), (0, 0));
    let fresh = import(&path, 0).unwrap().remove(0);
    assert!(load_checked(&cache, &fresh.source).is_ok());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn only_explicit_shared_release_invalidates_inflight_docx_metadata() {
    use std::{sync::mpsc::channel, time::Duration};
    let path = path("cross-thread-release");
    document(&path, &figure("a", ""), 0);
    let worker_path = path.clone();
    let (ready_out, ready) = channel();
    let (resume, resume_in) = channel();
    let worker = std::thread::spawn(move || {
        docx_source::with_source(
            &worker_path,
            "word/media/a.png",
            Some(0),
            DocxTransform::default(),
            |archive| {
                member_bytes(archive, "word/media/a.png")?;
                ready_out.send(())?;
                resume_in.recv_timeout(Duration::from_secs(5))?;
                Ok(())
            },
        )
    });
    ready.recv_timeout(Duration::from_secs(5)).unwrap();
    let before = docx_source::RELEASES.get();
    release_thread_documents();
    assert_eq!(docx_source::RELEASES.get(), before);
    release_shared_layouts();
    assert_eq!(docx_source::RELEASES.get(), before + 1);
    resume.send(()).unwrap();
    worker.join().unwrap().unwrap();
    assert!(
        !docx_source::cached(&path),
        "An older read in another worker must not repopulate the released cache"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn docx_limits_the_opened_handle_and_each_xml_part() {
    use std::io::Write;
    let path = path("member-limits");
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, cap) in [
        ("word/document.xml", MAX_DOCX_XML_BYTES),
        ("word/_rels/document.xml.rels", MAX_DOCX_RELS_BYTES),
    ] {
        zip.start_file(name, options).unwrap();
        std::io::copy(&mut std::io::repeat(b'a').take(cap + 1), &mut zip).unwrap();
        zip.flush().unwrap();
    }
    zip.finish().unwrap();
    assert!(open_docx_file(File::open(&path).unwrap(), 1).is_err());
    let mut ar = open_docx_archive(&path).unwrap();
    assert!(member_bytes(&mut ar, "word/document.xml").is_err());
    assert!(read_docx_relationships(&mut ar).is_err());
    assert_eq!(ar.expanded, 0);
    drop(ar);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn repeated_docx_occurrences_decode_once_and_keep_distinct_transforms() {
    let path = path("single-decode");
    let body = figure("a", "")
        + &figure("b", "")
        + &figure("a", "<xfrm flipH=\"1\"/>")
        + &figure("a", "<srcRect l=\"100000\"/>")
        + &figure("a", "");
    document(&path, &body, 0);
    let mut ar = open_docx_archive(&path).unwrap();
    let targets = read_docx_relationships(&mut ar).unwrap();
    let xml = member_bytes(&mut ar, "word/document.xml").unwrap();
    let figures = docx::figures(&xml, &targets).unwrap();
    let bytes = ["word/media/a.png", "word/media/b.png"]
        .iter()
        .map(|name| ar.zip.by_name(name).unwrap().size())
        .sum::<u64>();
    ar.expanded = MAX_SOURCE_BYTES - bytes;
    let checks = docx::validate_media(&mut ar, &figures).unwrap();
    assert_eq!(ar.expanded, MAX_SOURCE_BYTES);
    assert_eq!(
        checks.iter().map(Result::is_ok).collect::<Vec<_>>(),
        [true, true, true, false, true]
    );
    ar.expanded = MAX_SOURCE_BYTES - bytes + 1;
    assert!(docx::validate_media(&mut ar, &figures).is_err());
    drop(ar);
    assert_eq!(import(&path, 0).unwrap().len(), 4);
    std::fs::remove_file(path).unwrap();
}
