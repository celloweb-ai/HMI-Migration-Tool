# Private Windows OpenGL test renderer

The Windows CI runner returned `egui_glow requires opengl 2.0+` before producing its first UI screenshot. This tooling supplies a real software OpenGL implementation **only for automated tests**. The application still uses Glow, with no Rust, model, screenshot or OpenGL-version override changes. The official portable/MSI/Setup payload must contain no Mesa DLLs.

## Pinned distribution and notices

[pal1000/mesa-dist-win 26.3.3](https://github.com/pal1000/mesa-dist-win/releases/tag/26.3.3), published 2026-12-24, is an independently maintained Windows build of Mesa. It is not an application release or a Honeywell/AVEVA certification. The complete provenance and notice URLs are in [windows-test-gl.json](windows-test-gl.json).

| File | Bytes | SHA256 |
|---|---:|---|
| mesa3d-26.3.3-release-msvc.7z | 66311245 | `13e1eac06eae95235d9fc539479e76249aae620073db2a9f3724c25a4d92f48c` |
| x64/opengl32.dll | 139264 | `096d79fd497f064d8b8876a2d836365f42f31755e08b0e80e2a86d71748fcd5f` |
| x64/libgallium_wgl.dll | 61739008 | `05e99522986d33fa8189978e508adb65c6cf4b37178373f6bc74950e81ebb560` |

The archive digest was compared with the GitHub asset API and with the downloaded bytes. Both DLLs were separately hashed and inspected as x64 PE files. Their static imports require each other and Windows libraries; this build has no separate LLVM DLL. Runtime loading and rendering still require the native Windows checks below.

The provisioner copies the pinned distribution MIT notice, Mesa licensing information/MIT text, original copyright/license headers from the llvmpipe/WGL sources and LLVM 23.1.8 license into each private driver/runtime. These notices retain exact upstream bytes through their local `.gitattributes`; all have individual hashes in the manifest. Mesa notes that individual components can carry additional licenses. This is not a claim of a reconstructed file-level SBOM for the entire upstream build. No upstream `.cmd`, deployment utility, installer or registry operation is executed. The two selected DLLs and notices never enter the official product.

## CI commands

Use Windows **x64 Python** and the runner's 7-Zip. The provisioning directory and every evidence path must be new. For a given run/attempt:

```powershell
python tools/windows_test_gl.py provision --destination "evidence/.mesa-test-RUN-ATTEMPT"
python tools/windows_test_gl.py probe --driver "evidence/.mesa-test-RUN-ATTEMPT" --output "evidence/windows-opengl-RUN-ATTEMPT.json"
# Only after the native probe succeeds, run the normal complete build/acceptance job.
python tools/package.py --run-ui-acceptance --ui-test-renderer "evidence/.mesa-test-RUN-ATTEMPT" --ui-renderer-preflight "evidence/windows-opengl-RUN-ATTEMPT.json" --qa-directory "evidence/windows-ui-RUN-ATTEMPT"
```

`provision --archive PATH --seven-zip PATH` supports an already downloaded **identical** archive. It still verifies size and SHA before invoking 7-Zip. Extraction streams exactly two named members to controlled new paths and checks their sizes, hashes and x64 PE headers. It never extracts archive-supplied paths or runs deployment scripts. There is no retry or alternate-download fallback.

The early probe creates a real hidden Win32 window and WGL context, loads the pinned absolute DLL path, selects llvmpipe, reads `GL_VERSION`, `GL_VENDOR` and `GL_RENDERER`, and checks loaded OpenGL/Gallium module paths. It requires OpenGL >= 2.0 and a Mesa llvmpipe renderer. It writes JSON and a sibling `.log`, including on native failure. Version overrides (`MESA_GL_VERSION_OVERRIDE`, `MESA_GLES_VERSION_OVERRIDE`, `MESA_GLSL_VERSION_OVERRIDE`) are rejected. `GALLIUM_DRIVER=llvmpipe` and `LIBGL_ALWAYS_SOFTWARE=true` select a real driver; they do not invent a supported version.

The early probe does **not** create `windows-ui-*`, because package requires that directory to be new. Its JSON/log can be uploaded independently even if compilation never starts. `--ui-renderer-preflight` copies only these two text files into the new QA after checking their pinned identity; the native runtime probes and both GUIs still run again.

## Two separate native GUI runs

With `--ui-test-renderer`, package stages:

- `evidence/.source-ui-runtime-*`: a bit-identical copy of the original Cargo EXE;
- `evidence/.packaged-ui-runtime-*`: a bit-identical copy of the packaged EXE after icon embedding.

Both receive verified canonical assets/CRT/PDFium and the two pinned test DLLs. The originals, copies, assets and driver are checked before/between/after the GUI runs. Target and publishable product directories never receive the test driver. Each private runtime gets its own native WGL probe and then the actual existing 23-stage `--ui-smoke`; all state, geometry, Help-close, screenshot and hash gates remain mandatory. No renderer probe is counted as a GUI pass. A failure in either run prevents SHA/ZIP publication, without retry.

`accept_ui.py --test-renderer` is restricted to these private runtime prefixes under this checkout's `evidence/`. It retains the ordinary `accept_ui` behavior when the option is absent. Standalone callers must provision/stage a complete canonical private runtime first; the option is not a general DLL deployment utility.

The QA JSON records original/copy paths and hashes, renderer release/archive/file/notice hashes, explicit software environment and per-runtime native probe strings. `source-ui/renderer.json` and `packaged-ui/renderer.json` describe a separate WGL process using the same private driver; they do not claim instrumentation inside the application process. The actual application must independently render and pass all 23 stages. Normal shipped `ui-smoke*.json` reports retain their existing schema and byte identities.

Upload only `evidence/windows-ui-*/` plus `evidence/windows-opengl-*.json`/`.log`. Never upload `.mesa-test-*`, `.source-ui-runtime-*`, `.packaged-ui-runtime-*`, caches or private PDFs/probes. Package rejects test-driver contamination in the product and non-image/text payloads in successful UI evidence. Synthetic unit tests exercise orchestration, corruption and publication failures; they do not certify Windows rendering. The native CI probe, 46 screenshots, installers and human review remain separate required evidence.
