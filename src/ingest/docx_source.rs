//! Bind a saved DOCX source to its current DrawingML occurrence before decoding it.
//! The cache stores only bounded layout metadata, never image pixels or XML bytes.
use super::{docx, member_bytes, open_docx_archive, read_docx_relationships};
use crate::model::{DocxTransform, Source, SourceVersion};
use anyhow::{ensure, Context, Result};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};

const MAX_LAYOUTS: usize = 8;
const CACHE_BYTES: usize = 16 * 1024 * 1024;

struct Layout {
    figures: Vec<docx::Figure>,
    bytes: usize,
}
struct Entry {
    path: PathBuf,
    version: SourceVersion,
    layout: Arc<Layout>,
}
#[derive(Default)]
struct Cache {
    entries: VecDeque<Entry>,
    bytes: usize,
    generation: u64,
    #[cfg(test)]
    parses: std::collections::HashMap<PathBuf, usize>,
}
impl Cache {
    fn get(&mut self, path: &Path, version: SourceVersion) -> Option<Arc<Layout>> {
        let bytes = &mut self.bytes;
        self.entries.retain(|entry| {
            let keep = entry.path != path || entry.version == version;
            if !keep {
                *bytes = bytes.saturating_sub(entry.layout.bytes);
            }
            keep
        });
        let index = self
            .entries
            .iter()
            .position(|entry| entry.path == path && entry.version == version)?;
        let entry = self.entries.remove(index)?;
        let layout = entry.layout.clone();
        self.entries.push_back(entry);
        Some(layout)
    }
    fn insert(&mut self, path: &Path, version: SourceVersion, layout: Arc<Layout>) {
        while self.entries.len() >= MAX_LAYOUTS
            || self.bytes.saturating_add(layout.bytes) > CACHE_BYTES
        {
            let Some(entry) = self.entries.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(entry.layout.bytes);
        }
        self.bytes += layout.bytes;
        self.entries.push_back(Entry {
            path: path.to_owned(),
            version,
            layout,
        });
    }
}

#[derive(Default)]
pub(super) struct SourceCache {
    state: Mutex<Cache>,
}
impl SourceCache {
    fn lock(&self) -> MutexGuard<'_, Cache> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn clear(&self) {
        let mut cache = self.lock();
        let generation = cache.generation.wrapping_add(1);
        *cache = Cache {
            generation,
            ..Default::default()
        };
    }
    #[cfg(test)]
    pub(super) fn parse_count(&self, path: &Path) -> usize {
        self.lock().parses.get(path).copied().unwrap_or(0)
    }
    #[cfg(test)]
    pub(super) fn usage(&self) -> (usize, usize) {
        let cache = self.lock();
        (cache.entries.len(), cache.bytes)
    }
}

static LAYOUTS: OnceLock<SourceCache> = OnceLock::new();
fn layouts() -> &'static SourceCache {
    LAYOUTS.get_or_init(Default::default)
}

#[cfg(test)]
thread_local! {
    pub(super) static RELEASES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(super) fn release() {
    #[cfg(test)]
    RELEASES.set(RELEASES.get() + 1);
    layouts().clear();
}

fn read_layout(archive: &mut super::DocxArchive) -> Result<Arc<Layout>> {
    let targets = read_docx_relationships(archive)?;
    let xml = member_bytes(archive, "word/document.xml")?;
    let figures = docx::figures(&xml, &targets)?;
    let allocation = figures
        .capacity()
        .checked_mul(std::mem::size_of::<docx::Figure>())
        .ok_or_else(|| anyhow::anyhow!("Metadados de figuras DOCX excedem o limite"))?;
    let bytes = figures.iter().try_fold(allocation, |total, figure| {
        total
            .checked_add(figure.member.capacity())
            .filter(|&total| total <= CACHE_BYTES)
            .ok_or_else(|| anyhow::anyhow!("Alocação dos metadados DOCX excede 16 MiB"))
    })?;
    Ok(Arc::new(Layout { figures, bytes }))
}

fn validate(
    layout: &Layout,
    member: &str,
    occurrence: Option<usize>,
    transform: DocxTransform,
) -> Result<()> {
    let matches = |figure: &docx::Figure| figure.member == member && figure.transform == transform;
    if let Some(occurrence) = occurrence {
        ensure!(
            layout.figures.get(occurrence).is_some_and(matches),
            "A posição, a mídia ou a transformação desta figura mudou no DOCX. Importe o documento novamente e confirme o recorte para continuar."
        );
    } else {
        // Old sessions did not record the occurrence. Keep a provable unique
        // binding, including a repeated medium with a distinct saved transform.
        // Never guess which of several indistinguishable occurrences was meant.
        ensure!(
            layout.figures.iter().filter(|figure| matches(figure)).count() == 1,
            "Não foi possível confirmar a ocorrência desta figura de uma sessão DOCX antiga. Importe o documento novamente para identificar a figura com segurança."
        );
    }
    Ok(())
}

pub(super) fn with_source<T>(
    path: &Path,
    member: &str,
    occurrence: Option<usize>,
    transform: DocxTransform,
    read: impl FnOnce(&mut super::DocxArchive) -> Result<T>,
) -> Result<T> {
    with_cache(layouts(), path, member, occurrence, transform, read)
}

pub(super) fn with_cache<T>(
    cache: &SourceCache,
    path: &Path,
    member: &str,
    occurrence: Option<usize>,
    transform: DocxTransform,
    read: impl FnOnce(&mut super::DocxArchive) -> Result<T>,
) -> Result<T> {
    let generation = cache.lock().generation;
    let source = Source::Image(path.to_owned());
    let version = source.version()?;
    let mut archive = open_docx_archive(path)?;
    let cached = {
        let mut state = cache.lock();
        if state.generation == generation {
            state.get(path, version)
        } else {
            None
        }
    };
    let reused = cached.is_some();
    let layout = match cached {
        Some(layout) => layout,
        None => {
            // XML and image I/O happen outside the cache lock. Concurrent first
            // reads may parse independently, then share a single checked entry.
            let layout = read_layout(&mut archive).context(
                "Não foi possível validar a estrutura desta figura DOCX. Importe o documento novamente para continuar.",
            )?;
            #[cfg(test)]
            {
                *cache.lock().parses.entry(path.to_owned()).or_default() += 1;
            }
            layout
        }
    };
    let result = validate(&layout, member, occurrence, transform).and_then(|()| read(&mut archive));
    ensure!(
        source.version()? == version,
        "O DOCX mudou durante o carregamento da figura. Importe o documento novamente."
    );
    if !reused {
        // Publish only after proving that the XML and media came from the same
        // stable source revision. A rejected saved source may reuse this layout
        // on retry instead of repeatedly inflating the same XML.
        let mut state = cache.lock();
        if state.generation == generation && state.get(path, version).is_none() {
            state.insert(path, version, layout);
        }
    }
    result
}

#[cfg(test)]
pub(super) fn cached(path: &Path) -> bool {
    layouts()
        .lock()
        .entries
        .iter()
        .any(|entry| entry.path == path)
}
