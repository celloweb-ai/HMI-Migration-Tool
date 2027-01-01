//! Undo retains a bounded estimate of project data, rather than twenty unbounded clones.
use crate::{model::Source, session::Session};
use std::{
    collections::VecDeque,
    mem::size_of,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Coalescer {
    previous: Option<(Instant, u64)>,
}
impl Coalescer {
    pub fn reset(&mut self) {
        self.previous = None;
    }
    pub fn should_snapshot(&mut self, key: u64) -> bool {
        self.at(key, Instant::now())
    }
    fn at(&mut self, key: u64, now: Instant) -> bool {
        let recent = self.previous.is_some_and(|(time, old)| {
            old == key && now.saturating_duration_since(time) < Duration::from_millis(700)
        });
        self.previous = Some((now, key));
        !recent
    }
}

pub(crate) struct History {
    entries: VecDeque<(Session, usize)>,
    retained_bytes: usize,
    budget: usize,
}
impl Default for History {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            retained_bytes: 0,
            budget: 128 * 1024 * 1024,
        }
    }
}
impl History {
    pub(crate) fn contains_path(&self, path: &std::path::Path) -> bool {
        self.entries
            .iter()
            .any(|(entry, _)| entry.session_path.as_deref() == Some(path))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn push_back(&mut self, session: Session) {
        let bytes = estimated_bytes(&session);
        self.retained_bytes = self.retained_bytes.saturating_add(bytes);
        self.entries.push_back((session, bytes));
        // Keep one undo even for a single unusually large project.
        while self.entries.len() > 1
            && (self.entries.len() > 20 || self.retained_bytes > self.budget)
        {
            if let Some((_, bytes)) = self.entries.pop_front() {
                self.retained_bytes = self.retained_bytes.saturating_sub(bytes);
            }
        }
    }
    pub fn pop_back(&mut self) -> Option<Session> {
        self.entries.pop_back().map(|(session, bytes)| {
            self.retained_bytes = self.retained_bytes.saturating_sub(bytes);
            session
        })
    }
}
fn estimated_bytes(session: &Session) -> usize {
    let mut bytes =
        size_of::<Session>() + session.pages.capacity() * size_of::<crate::model::Page>();
    bytes += session
        .session_path
        .as_ref()
        .map_or(0, |p| p.capacity() * 2);
    bytes += session.settings.interactive_controls.capacity() * size_of::<String>();
    bytes += session
        .settings
        .interactive_controls
        .iter()
        .map(String::capacity)
        .sum::<usize>();
    for page in &session.pages {
        // BTreeMap nodes are heap allocations, not part of size_of::<Page>().
        // Reserve entry payload plus conservative node/edge overhead.
        bytes = bytes.saturating_add(page.ocr_reclassifications.len().saturating_mul(
            size_of::<(u64, crate::model::ReviewChoice)>() + 4 * size_of::<usize>(),
        ));
        bytes += page.analysis_recognition.as_ref().map_or(0, Vec::capacity);
        bytes += page.readout_links.capacity() * size_of::<crate::review::ReadoutLink>();
        bytes += page.pixel_cleanups.capacity() * size_of::<crate::model::PixelCleanup>();
        for cleanup in &page.pixel_cleanups {
            bytes += cleanup.reason.capacity() + cleanup.source.path().capacity() * 2;
            if let Source::Docx { member, .. } = &cleanup.source {
                bytes += member.capacity();
            }
        }
        bytes = bytes.saturating_add(page.label.capacity());
        bytes = bytes.saturating_add(page.source.path().capacity() * 2);
        if let Source::Docx { member, .. } = &page.source {
            bytes = bytes.saturating_add(member.capacity());
        }
        bytes = bytes.saturating_add(page.regions.capacity() * size_of::<crate::model::Region>());
        for region in &page.regions {
            bytes = bytes.saturating_add(region.text.capacity());
        }
        bytes = bytes.saturating_add(page.warnings.capacity() * size_of::<String>());
        for warning in &page.warnings {
            bytes = bytes.saturating_add(warning.capacity());
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxN, Kind, Page, Region, Settings};
    #[test]
    fn different_controls_discrete_actions_and_releases_end_undo_coalescing() {
        let mut coalescer = Coalescer::default();
        let now = Instant::now();
        assert!(coalescer.at(1, now));
        assert!(!coalescer.at(1, now + Duration::from_millis(10)));
        assert!(coalescer.at(2, now + Duration::from_millis(20)));
        coalescer.reset();
        assert!(coalescer.at(2, now + Duration::from_millis(30)));
        assert!(coalescer.at(2, now + Duration::from_secs(1)));
    }
    #[test]
    fn large_undo_states_are_bounded_and_keep_the_latest_project_path() {
        let mut history = History {
            budget: 4000,
            ..History::default()
        };
        for id in 0..20 {
            let mut page = Page::new(id, "screen".into(), Source::Image("source.png".into()));
            page.regions.push(Region {
                manual: true,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: None,
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "label".repeat(200),
                rect: BoxN::default(),
                kind: Kind::Label,
            });
            history.push_back(Session {
                version: crate::versions::SESSION_SCHEMA,
                pages: vec![page],
                settings: Settings::default(),
                workflow: None,
                session_path: Some(format!("project-{id}.pivision").into()),
            });
            assert!(history.retained_bytes <= history.budget || history.len() == 1);
        }
        assert!(history.len() < 20);
        assert_eq!(
            history.pop_back().unwrap().session_path.unwrap(),
            std::path::PathBuf::from("project-19.pivision")
        );
    }
    #[test]
    fn recovered_decision_maps_count_toward_undo_budget() {
        let page = Page::new(0, "screen".into(), Source::Image("missing.png".into()));
        let mut session = Session {
            version: crate::versions::SESSION_SCHEMA,
            pages: vec![page],
            settings: Settings::default(),
            workflow: None,
            session_path: None,
        };
        let small = estimated_bytes(&session);
        for id in 0..1000 {
            session.pages[0]
                .ocr_reclassifications
                .insert(id, crate::model::ReviewChoice::Keep);
        }
        let large = estimated_bytes(&session);
        assert!(large >= small + 1000 * size_of::<(u64, crate::model::ReviewChoice)>());
        let mut history = History {
            budget: large + 1,
            ..History::default()
        };
        history.push_back(session.clone());
        history.push_back(session);
        assert_eq!(history.len(), 1);
        assert_eq!(history.retained_bytes, large);
    }
}
