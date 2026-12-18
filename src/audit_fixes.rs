//! Acceptance regressions for A01–A21; historical audit probes asserted the defects.
use crate::{export, inventory, model::*, processing, review};
use image::{Rgb, RgbImage};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};

static FIXTURE: AtomicU64 = AtomicU64::new(0);
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "hmi-fix21-{}-{}",
            std::process::id(),
            FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn ready(&self, name: &str, image: &RgbImage) -> Page {
        let path = self.0.join(format!("{name}.png"));
        image.save(&path).unwrap();
        let mut p = Page::new(0, name.into(), Source::Image(path));
        p.selected = true;
        p.confirm_crop();
        p.apply_ocr_result(vec![], 0., p.source.version().unwrap());
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn region(kind: Kind, text: &str, rect: BoxN) -> Region {
    Region {
        uid: new_region_id(),
        removal_requested: false,
        kind,
        text: text.into(),
        rect,
        manual: false,
        remove: true,
        numeric_only: kind == Kind::Value,
        number_bbox: (kind == Kind::Value).then_some(rect),
        confidence: Some(1.),
        independently_confirmed: true,
        review_choice: None,
    }
}
fn settings() -> Settings {
    Settings {
        onnx_seg_mode: OnnxSegMode::Off,
        deskew: false,
        trim_system_chrome: false,
        clean_experion_controls: false,
        remove_colored_borders: false,
        ..Settings::default()
    }
}

#[test]
fn a01_reviewed_export_rejects_changed_source_before_reanalysis_and_publication() {
    let f = Fixture::new();
    let img = RgbImage::from_pixel(160, 100, Rgb([192; 3]));
    let p = f.ready("source", &img);
    let s = settings();
    let approval = export::review_configuration(std::slice::from_ref(&p), &s);
    RgbImage::from_pixel(161, 100, Rgb([192; 3]))
        .save(p.source.path())
        .unwrap();
    let zip = f.0.join("rejected.zip");
    let result = export::export_reviewed(
        vec![p],
        s,
        &zip,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
        &approval,
    );
    assert!(result.is_err());
    assert!(!zip.exists());
    assert!(!zip.with_extension("zip.partial").exists());
}
#[test]
fn a01_reviewed_export_rechecks_after_dispatch_and_rejects_policy_drift() {
    let f = Fixture::new();
    let img = RgbImage::from_pixel(160, 100, Rgb([192; 3]));
    let p = f.ready("dispatch", &img);
    let s = settings();
    let approval = export::review_configuration(std::slice::from_ref(&p), &s);
    let source = p.source.path().to_owned();
    let zip = f.0.join("race.zip");
    let result = export::export_reviewed(
        vec![p.clone()],
        s.clone(),
        &zip,
        Arc::new(AtomicBool::new(false)),
        |i, _, _| {
            if i == 0 {
                RgbImage::from_pixel(162, 100, Rgb([192; 3]))
                    .save(&source)
                    .unwrap();
            }
        },
        &approval,
    );
    assert!(result.is_err());
    assert!(!zip.exists());
    let mut changed = s;
    changed.remove_values = !changed.remove_values;
    assert!(export::export_reviewed(
        vec![p],
        changed,
        &zip,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {},
        &approval
    )
    .is_err());
}
#[test]
fn a02_final_qa_failure_never_counts_as_a_successful_image() {
    let f = Fixture::new();
    let img = RgbImage::from_fn(400, 220, |x, y| {
        if (140..260).contains(&x) && (60..160).contains(&y) {
            Rgb([230, 20, 20])
        } else {
            Rgb([192; 3])
        }
    });
    let p = f.ready("qa", &img);
    let s = settings();
    assert!(
        !processing::render_final(&image::DynamicImage::ImageRgb8(img), &p, &s)
            .qa
            .passed
    );
    let zip = f.0.join("qa.zip");
    assert!(export::export(
        vec![p],
        s,
        &zip,
        Arc::new(AtomicBool::new(false)),
        |_, _, _| {}
    )
    .is_err());
    assert!(!zip.exists());
    assert!(!zip.with_extension("zip.partial").exists());
}
#[test]
fn a03_requested_pending_survives_ocr_and_session_but_unrequested_doubt_is_informational() {
    let mut p = Page::new(0, "pending".into(), Source::Image("unused.png".into()));
    let mut r = region(Kind::Value, "", BoxN::default());
    r.numeric_only = false;
    r.manual = true;
    r.choose(ReviewChoice::Remove);
    p.regions.push(r);
    p.replace_ocr_regions(vec![]);
    assert_eq!(review::choice(&p, 0, &settings()), ReviewChoice::Pending);
    assert_eq!(
        export::validate_for_export(std::slice::from_ref(&p), &settings()).len(),
        1
    );
    let mut loaded: Page = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
    loaded.normalize_loaded_session();
    assert!(loaded.regions[0].removal_requested);
    loaded.regions[0].choose(ReviewChoice::Keep);
    assert!(export::validate_for_export(&[loaded], &settings()).is_empty());
    p.regions[0].removal_requested = false;
    assert!(export::validate_for_export(&[p], &settings()).is_empty());
}
#[test]
fn a04_stale_inventory_cannot_replace_a_protection_at_the_same_bounds() {
    let f = Fixture::new();
    let mut p = f.ready("identity", &RgbImage::from_pixel(80, 60, Rgb([192; 3])));
    p.regions = vec![
        region(Kind::Value, "12.5", BoxN::default()),
        region(Kind::Protect, "KEEP", BoxN::default()),
    ];
    let rows = inventory::collect(
        std::slice::from_ref(&p),
        &settings(),
        &AtomicBool::new(false),
        |_, _, _| {},
    )
    .unwrap();
    p.regions.remove(0);
    let before = p.regions[0].clone();
    assert!(inventory::apply(
        &rows[..1],
        std::slice::from_ref(&p),
        &AtomicBool::new(false)
    )
    .is_err());
    assert_eq!(p.regions[0], before);
    let mut reordered = vec![region(Kind::Label, "Other", BoxN::default())];
    reordered.extend(p.regions.clone());
    p.regions = reordered;
    assert!(inventory::apply(&rows[1..], &[p], &AtomicBool::new(false)).is_ok());
}
#[test]
fn a05_rotated_inventory_translation_and_resize_do_not_expand_masks() {
    for angle in [0., 1., -1., 2.5, -2.5, 5., -5.] {
        let g = processing::ImageGeometry::new((800, 400), (0, 0, 800, 400), angle, (3072, 1806));
        let mut source = BoxN {
            x: 0.2,
            y: 0.3,
            w: 0.2,
            h: 0.04,
        };
        for _ in 0..5 {
            let mut target = g.map_rect(source).unwrap();
            target.x += 0.005;
            let next = g.unmap_edit(source, target).unwrap();
            assert!(
                (next.w - source.w).abs() < 1e-6 && (next.h - source.h).abs() < 1e-6,
                "{angle}"
            );
            source = next;
        }
        let mut target = g.map_rect(source).unwrap();
        target.w *= 1.05;
        target.h *= 1.03;
        let resized = g.unmap_edit(source, target).unwrap();
        let projected = g.map_rect(resized).unwrap();
        for d in [
            target.x - projected.x,
            target.y - projected.y,
            target.w - projected.w,
            target.h - projected.h,
        ] {
            assert!(d.abs() < 1e-5, "{angle}: {d}");
        }
    }
}
