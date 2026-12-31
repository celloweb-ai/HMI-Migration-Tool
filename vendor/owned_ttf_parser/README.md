# Font adapter

The app, epaint and imageproc share ab_glyph. Its owned font adapter still
requires the discontinued ttf-parser. This local copy keeps the wrapper's
borrowed and owned font APIs and uses the maintained [Xberg parser](https://crates.io/crates/xberg-ttf-parser/1.1.0).
Only the dependency declaration and packaging metadata differ from the
original Cargo.toml.orig. Source files and LICENSE are from the archive
identified in NOTICE.

Remove the patch when the upstream wrapper supports a maintained parser.
Check the Windows dependency trees, glyph metrics and contours, both UI
languages and normalized output pixels before changing the parser.
