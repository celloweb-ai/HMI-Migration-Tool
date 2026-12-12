//! Per-recognition timings for local diagnostics. No document contents are recorded.
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    time::Instant,
};

#[derive(Clone, Default, serde::Serialize)]
pub(crate) struct Report {
    pub elapsed_ms: f64,
    pub cache_hit: bool,
    pub device: Option<&'static str>,
    pub warnings: Vec<String>,
    pub stages: BTreeMap<&'static str, StageReport>,
}

#[derive(Clone, Default, serde::Serialize)]
pub(crate) struct StageReport {
    calls: usize,
    elapsed_ms: f64,
}

thread_local! {
    static REPORT: RefCell<Option<Report>> = const { RefCell::new(None) };
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn last_report() -> Option<Report> {
    REPORT.with(|r| r.borrow().clone())
}

pub(super) fn cache_hit() {
    REPORT.with(|r| {
        if let Some(report) = r.borrow_mut().as_mut() {
            report.cache_hit = true;
        }
    });
}
pub(super) fn device(name: &'static str) {
    REPORT.with(|report| {
        if let Some(report) = report.borrow_mut().as_mut() {
            report.device = Some(name);
        }
    });
}
pub(super) fn warning(message: String) {
    REPORT.with(|r| {
        if let Some(report) = r.borrow_mut().as_mut() {
            report.warnings.push(message);
        }
    });
}

pub(super) struct Session(Instant);

pub(super) fn start() -> Session {
    REPORT.with(|r| *r.borrow_mut() = Some(Report::default()));
    ACTIVE.set(true);
    Session(Instant::now())
}

impl Drop for Session {
    fn drop(&mut self) {
        ACTIVE.set(false);
        REPORT.with(|r| {
            if let Some(report) = r.borrow_mut().as_mut() {
                report.elapsed_ms = self.0.elapsed().as_secs_f64() * 1000.;
            }
        });
    }
}

pub(super) struct Stage(&'static str, Instant, bool);

pub(super) fn stage(name: &'static str) -> Stage {
    Stage(name, Instant::now(), ACTIVE.get())
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.2 {
            return;
        }
        REPORT.with(|r| {
            if let Some(report) = r.borrow_mut().as_mut() {
                let stage = report.stages.entry(self.0).or_default();
                stage.calls += 1;
                stage.elapsed_ms += self.1.elapsed().as_secs_f64() * 1000.;
            }
        });
    }
}
