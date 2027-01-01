//! Independent compatibility boundaries. The initial split preserves the existing
//! wire values, cache keys, review identities and QA manifests byte for byte.

/// Saved sessions, workflows and their migrations.
pub(crate) const SESSION_SCHEMA: u32 = 37;
/// Page recognition, associated regions and in-memory analysis results.
pub(crate) const PAGE_ANALYSIS: u32 = 41;
/// Thumbnail generation and its disk cache.
pub(crate) const THUMBNAIL_CACHE: u32 = 36;
/// Normalization, approval, final masks, inspection and benchmark evidence.
pub(crate) const RENDER_PIPELINE: u32 = 42;
