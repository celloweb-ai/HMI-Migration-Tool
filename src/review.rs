//! Review and export policy for occurrences in the shared page model.
pub use crate::model::readouts::{occurrences, Occurrence, ReadoutLink, ReadoutRole};
pub(crate) use crate::model::readouts::{rect_key, unresolved_links};
#[cfg(test)]
use crate::model::{
    readouts::{unique, unit_score, SCORES},
    spatial::Spatial,
    BoxN, Region,
};
use crate::model::{Kind, Page, ReviewChoice, Settings};
#[cfg(test)]
#[path = "review/regression.rs"]
mod regression;

pub(crate) const UNPROVEN_REMOVAL: &str = "A leitura solicitada não tem tinta numérica confirmada";

pub struct Policy {
    page: Page,
}
impl Policy {
    pub fn new(page: &Page) -> Self {
        let mut page = page.clone();
        page.apply_operational_policy();
        Self { page }
    }
    /// Pending analysis preserves the region. Only an active request to erase
    /// an unproven numeric mask violates the removal contract.
    pub fn invalid_removal(&self, index: usize) -> bool {
        self.page.regions[index].blocks_export()
    }
    pub fn issue(&self, index: usize) -> Option<&'static str> {
        let r = self.page.regions.get(index)?;
        if r.review_choice == Some(ReviewChoice::Pending) {
            return Some("A análise da ocorrência aguarda confirmação");
        }
        if matches!(
            r.kind,
            Kind::Unit | Kind::Protect | Kind::Tag | Kind::Label | Kind::Interlock
        ) {
            return None;
        }
        if !r.remove {
            return None;
        }
        if r.blocks_export() {
            return Some(UNPROVEN_REMOVAL);
        }
        // Pixel guards own Unit/Protect/static overlaps; a coarse rectangle
        // intersection must not create an impossible operator choice.
        None
    }
    pub fn requested_issue(&self, index: usize, _settings: &Settings) -> Option<&'static str> {
        self.issue(index)
    }
    pub fn choice(&self, index: usize, settings: &Settings) -> ReviewChoice {
        let r = &self.page.regions[index];
        if self.requested_issue(index, settings).is_some()
            || r.review_choice == Some(ReviewChoice::Pending)
        {
            return ReviewChoice::Pending;
        }
        if crate::processing::removal_action(r, &self.page, settings) != "preserved" {
            ReviewChoice::Remove
        } else {
            ReviewChoice::Keep
        }
    }
}
#[cfg(test)]
pub fn issue(page: &Page, index: usize) -> Option<&'static str> {
    Policy::new(page).issue(index)
}
#[cfg(test)]
pub fn choice(page: &Page, index: usize, settings: &Settings) -> ReviewChoice {
    Policy::new(page).choice(index, settings)
}
#[cfg(test)]
pub fn first_requested_issue(page: &Page, settings: &Settings) -> Option<usize> {
    let policy = Policy::new(page);
    (0..page.regions.len()).find(|&i| policy.requested_issue(i, settings).is_some())
}
pub fn choices(page: &Page, settings: &Settings) -> Vec<ReviewChoice> {
    let policy = Policy::new(page);
    (0..page.regions.len())
        .map(|i| policy.choice(i, settings))
        .collect()
}
