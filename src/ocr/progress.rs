//! Scoped recognition progress. Parallel inference captures its own observer;
//! another job or project never inherits an earlier observer.
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub batch: usize,
    pub stage: &'static str,
    pub completed: usize,
    pub total: usize,
}
impl Default for Progress {
    fn default() -> Self {
        Self {
            batch: 0,
            stage: "Inicializando reconhecimento",
            completed: 0,
            total: 1,
        }
    }
}
impl Progress {
    pub(crate) fn update(&mut self, next: Self) {
        if next.batch > self.batch || next.batch == self.batch && next.completed >= self.completed {
            *self = next;
        }
    }
}
type Observer = Arc<dyn Fn(Progress) + Send + Sync>;
thread_local! { static OBSERVER: RefCell<Option<Observer>> = const { RefCell::new(None) }; }
pub(crate) struct Observation(Option<Observer>);
pub(crate) fn observe(observer: impl Fn(Progress) + Send + Sync + 'static) -> Observation {
    Observation(OBSERVER.with(|current| current.replace(Some(Arc::new(observer)))))
}
impl Drop for Observation {
    fn drop(&mut self) {
        OBSERVER.with(|current| current.replace(self.0.take()));
    }
}
pub(super) struct Batch {
    id: usize,
    observer: Option<Observer>,
    stage: &'static str,
    total: usize,
    completed: AtomicUsize,
}
impl Batch {
    pub(super) fn new(stage: &'static str, total: usize) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let batch = Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            observer: OBSERVER.with(|o| o.borrow().clone()),
            stage,
            total,
            completed: AtomicUsize::new(0),
        };
        if total > 0 {
            batch.report(0);
        }
        batch
    }
    fn report(&self, completed: usize) {
        if let Some(observer) = &self.observer {
            observer(Progress {
                batch: self.id,
                stage: self.stage,
                completed: completed.min(self.total),
                total: self.total.max(1),
            });
        }
    }
    pub(super) fn complete(&self) {
        self.report(self.completed.fetch_add(1, Ordering::Relaxed) + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parallel_completion_is_scoped_and_reports_only_finished_units() {
        let records = Arc::new(std::sync::Mutex::new(Vec::new()));
        let saved = records.clone();
        {
            let _scope = observe(move |p| saved.lock().unwrap().push(p));
            let batch = Arc::new(Batch::new("Blocos de texto", 4));
            std::thread::scope(|s| {
                for _ in 0..4 {
                    let b = batch.clone();
                    s.spawn(move || b.complete());
                }
            });
        }
        Batch::new("Unrelated", 1).complete();
        let records = records.lock().unwrap();
        assert_eq!(records.len(), 5);
        let mut completed: Vec<_> = records.iter().map(|p| p.completed).collect();
        completed.sort_unstable();
        assert_eq!(completed, vec![0, 1, 2, 3, 4]);
        assert!(records
            .iter()
            .all(|p| p.total == 4 && p.stage == "Blocos de texto"));
    }
}
