use super::HmiSegMap;
use std::{collections::VecDeque, sync::Arc};

pub(super) struct MapCache {
    entries: VecDeque<(u64, Arc<HmiSegMap>)>,
    budget: usize,
}
impl Default for MapCache {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            budget: 256 * 1024 * 1024,
        }
    }
}
impl MapCache {
    pub fn get(&mut self, key: u64) -> Option<Arc<HmiSegMap>> {
        let index = self.entries.iter().position(|entry| entry.0 == key)?;
        let entry = self.entries.remove(index)?;
        let value = Arc::clone(&entry.1);
        self.entries.push_back(entry);
        Some(value)
    }
    pub fn insert(&mut self, key: u64, value: Arc<HmiSegMap>) {
        self.entries.retain(|entry| entry.0 != key);
        self.entries.push_back((key, value));
        let bytes = |map: &HmiSegMap| {
            map.class_ids.len().saturating_add(
                map.confidences
                    .len()
                    .saturating_mul(std::mem::size_of::<f32>()),
            )
        };
        while self.entries.len() > 6
            || (self.entries.len() > 1
                && self
                    .entries
                    .iter()
                    .map(|entry| bytes(&entry.1))
                    .sum::<usize>()
                    > self.budget)
        {
            self.entries.pop_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revisiting_a_page_keeps_it_recent_and_memory_is_bounded() {
        let mut cache = MapCache::default();
        let make = || {
            Arc::new(HmiSegMap {
                width: 10,
                height: 10,
                class_ids: vec![0; 100],
                confidences: vec![1.; 100],
            })
        };
        for key in 0..6 {
            cache.insert(key, make());
        }
        let first = cache.get(0).unwrap();
        cache.insert(6, make());
        assert!(cache.get(1).is_none());
        assert!(Arc::ptr_eq(&first, &cache.get(0).unwrap()));
        cache.budget = 600;
        cache.insert(7, make());
        assert_eq!(cache.entries.len(), 1);
    }
}
