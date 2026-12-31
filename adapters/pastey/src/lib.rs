//! The two upstream crates still import `paste::`. Keep only their entry points.
//! All macro expansion is performed by the maintained pastey proc-macro.
#![forbid(unsafe_code)]

pub use pastey::{item, paste};
