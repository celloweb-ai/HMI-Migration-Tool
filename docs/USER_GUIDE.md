# HMI Migration Tool — User guide

## Start here

HMI Migration Tool prepares synoptic backgrounds for rebuilding objects in PI Vision. The workflow has three steps: Select screens → Crop display → Review and export.

The initial configuration keeps the source appearance. The fixed output profile is 3072 × 1806 px, preserving proportions. Each screen receives lossless PNG and quality-100 JPG; the same ZIP includes Tags.xlsx.

### Your first package

1. Choose Add files and select only the screens you intend to migrate.
2. Open Crop display, check each crop and include the synoptic title.
3. Click Confirm crops. Preparation starts automatically; follow OCR progress and the comparisons that become ready.
4. Inspect the normalized image, decide what to keep or remove, and resolve the reported blockers.
5. Click Export ZIP, choose a destination, and check the report and package.

Source files are preserved. Save a session before closing or starting another job to resume your crops and decisions.

## Install and prepare

Use the MSI/EXE installer or the complete portable folder. For the portable app, run HMI_Migration_Tool.exe together with its supporting files. The OCR components are included in the package.

### ZIP downloaded on Windows

Before extracting, open the ZIP's Properties, select Unblock if offered, and apply. The PowerShell alternative is below; replace package.zip with the downloaded filename.

~~~powershell
Unblock-File -LiteralPath '.\package.zip'
~~~

Extract the ZIP and run Desbloquear.cmd in the extracted folder. This helper unblocks package files without changing global Windows policies. gh run download, internal file shares and Intune are distribution alternatives for the responsible team.

The installer creates shortcuts in the current user's Start menu and Desktop. Check the version in Help → About. Help → Open demo lets you explore the workflow with a sample image.

## 1. Select screens

Use Add files, File → Add files, or drag files into the window. The dialog starts with all supported formats: PDF, DOCX with embedded raster media, PNG, JPG/JPEG, BMP and TIF/TIFF.

A session accepts one PDF/DOCX document or an image batch. Do not mix documents and images in one import. Split multi-frame TIFF into single-frame images. Embedded Word vector figures do not replace the supported raster media.

### Choose the batch

- The queue starts with no screens selected. Check the desired thumbnails and verify the count.
- Bulk selection offers all, none and a range. Use the displayed positions starting at 1; for example, 1-3, 5.
- The name filter narrows the list. Search in document finds PDF/DOCX content; Previous and Next navigate results.
- Inspect thumbnails. Double-clicking selects a card and opens cropping; enlargement controls let you examine the source.
- Return to this step to change which screens will be exported.

A rejected import preserves the current project. When replacing unsaved work, choose save, discard or cancel as prompted.

## 2. Crop display

Include the synoptic and its title while excluding document logos, stamps and margins. Detect batch frames proposes crops for selected screens; check each proposal.

### Correct the crop

- Use Crop display and drag corner or edge handles. The magnifier helps check the boundary.
- Use full page restores the source framing when it is already suitable or you need to start again.
- Copy crop to selected applies the same proportional position. Check pages with different sizes or layouts.
- Precision and skew provides X, Y, width and height in px or %. Apply manual skew correction only when needed.
- Remove station interface controls removal of supervisory bars and borders while preserving the title. Check its effect in the comparison.

The crop is freeform. The app fits content proportionally into the fixed profile; you do not need to force 16:9 or choose a resolution.

After checking selected screens, click Confirm crops. This validates crops, opens review and automatically starts batch preparation.

## Automatic preparation

The focused screen has priority. Review each ready comparison while the rest continues in the background. Progress reports the ready count and actual phase.

- Recognizing text (OCR): the app is reading source text.
- Reusing OCR: a compatible recognition result is available.
- Preparing comparison: the normalized image and its protections are being calculated.

Going back and forward with unchanged crops reuses valid analysis. Changing a decision or visual adjustment refreshes the preview; a changed source or crop may require analysis of the affected screen.

Cancel preserves completed results. Use Resume preparation or Try again when offered. Cancellation occurs between processing calls; an active call may need to finish.

If a screen fails, read its error before retrying. Reanalyze recovers missing, stale or failed analysis; you do not need to start OCR manually after Confirm crops.

## 3. Review and decide

Check every selected screen. OCR suggests regions and associations but can miss characters or confuse readings, units and labels. Compare with the source before authorizing removal.

### Review items

- Review pending items shows how many items need checking on the current screen. Pending only filters the list; All elements also shows completed decisions.
- Next pending item highlights another candidate. More review options sets navigation to this screen or the selected screens.
- Click an item to highlight it. If boxes overlap, choose the correct element from the displayed list.
- Keep preserves the selected occurrence. Remove confirms its removal while preserving the associated unit. The current decision appears below the buttons.
- Correct region and association contains number/unit splitting and tag/unit association corrections.
- More review options → Select multiple regions in image selects boxes by rectangle. Ctrl or Shift extends selection; selection alone does not alter the image.
- Apply to multiple items is collapsed. Choose the group, Keep or Remove and the scope. Preview changes shows how many items and screens will change; Confirm changes applies the proposal. Uncertain items and manual preservation decisions are not removed in bulk. Ctrl+Z undoes the operation.

A candidate retained because of uncertainty is not automatically a requested removal. Validation distinguishes warnings from blockers. Do not confirm doubtful content merely to empty the list.

### Optional MOS and alarms

Open MOS and alarms (optional). Each occurrence has its own Remove choice: checking confirms removal; unchecking keeps it in the synoptic. Locate highlights that occurrence. Choices are saved in the session and respected in PNG/JPG.

The list includes recognized modes M, M*, MOS, MSUO and ASUO, plus alarm limits L, LL, H and HH. L or h used as engineering units remain separate from these decisions.

Tags, units, the title and identification seals are protected. Cleanup can neutralize an activated PSD/ESD/HIPPS indication and pump states while preserving identification. Also inspect valves, pipes, levels, outlines and graduations in the normalized image.

## Compare and edit regions

Two panels displays source and normalized images side by side. Comparison aligns the layers and lets you drag the divider inside the image. Sync zoom is the default; percentages may differ because the original page and final canvas have different dimensions.

Use + and −, 100%, Fit and the image enlargement control. Ctrl+wheel zooms at the cursor. Space+drag or the middle button pans. In comparison, drag the background to pan and the divider to reveal before/after.

Colored selection boxes appear on the original. The normalized image shows the output pixels without these boxes, even while hovered. A mark also present in the PNG belongs to the result and needs review.

### Correct an item

- Use Preserve region and draw over the source symbol or text. Protect has priority over cleanup.
- For a missing reading, use Mark value, frame only the reading and open its editor. Enter the correct number or use Recognize text (OCR) on an empty box when available.
- A generic box without numeric confirmation does not authorize erasure. Check its text and boundaries before requesting removal.
- Split value and unit, or Split number and unit in the editor, lets you retain the unit. Remove value and unit is a different explicit decision.
- Tag and unit for this reading corrects that occurrence's association, also used in inventory and the workbook.
- Delete removes a review box; it is not an eraser. Use Keep or Confirm removal to decide the output, and Ctrl+Z to undo a deletion.

## Image adjustments

Original appearance is the starting point. Under Image adjustments → Advanced settings, Treat degraded image applies conservative noise reduction. Leave it off for clean sources and inspect fine lines and text.

Customize background color matches the canvas to the destination. Check text, line and seal contrast after changing color. This does not replace reviewing protected regions.

Older sessions may contain active legacy adjustments. The app identifies them; Restore adjustments returns to the image defaults in one reversible step. It does not replace checking selection and crops.

Enlarging or treating an image cannot recover missing source details. Prefer a sharp source and avoid recompressing it before import.

## Export and check the package

Click Export ZIP in Review and export. The app follows queued work and checks source, crop, analysis, mandatory decisions and QA. If blocked, use Review issue and inspect the indicated screen or region.

QA is the automatic quality check: it checks final dimensions, protections, outlines and detected residue. It helps locate problems and complements your visual inspection.

After approval, choose the ZIP name and folder. Cancelling the destination returns to review. Choose a new name if the destination already exists.

### ZIP contents

- displays/: one lossless PNG and one quality-100 JPG per successfully exported screen.
- Tags.xlsx: tags, original readings, units, coordinates and corresponding image filenames.
- Images use 3072 × 1806 px, preserving proportions and adding margins when needed. PNG and JPG are included in the same package.

PNG preserves the normalized preview's pixels. JPG remains lossy even at quality 100; prefer PNG for text and line fidelity.

Check the count and destination in the report. For Partial export, inspect failures: the ZIP does not represent every selected screen. Correct the issues and export under another name. Open destination folder shows where it was saved.

After a review change, an earlier result is marked as historical. Export again to obtain a package reflecting current decisions.

## Tags and inventory

Tags.xlsx is included automatically. Its Tags sheet provides screen, tag, original reading, unit, normalized and pixel position/size, and PNG/JPG filenames. Normalized coordinates use 0 to 1 and refer to the final canvas.

A tag can have several occurrences. Reading or unit fields may be empty without a unique confirmed association. Check Tag and unit for this reading to correct the link.

For spreadsheet editing of regions or integration, use Analysis and tags → Inventory → Export inventory… as UTF-8 CSV, XLSX or JSON. This editable inventory differs from Tags.xlsx.

Use Import inventory… within the same review. You can edit text, type, decision and final coordinates, either normalized or in pixels; when changing both representations, they must agree. Preserve identities, revision, source signature, source_* fields and the geometry field. Do not reuse rows from deleted regions. Re-export incompatible older inventories. A rejected import does not partially apply changes.

The unit, value and policy_action fields are derived and for reference only: editing them does not change the review. Correct associations in Tag and unit for this reading. In CSV, preserve text_encoding; this marker safely restores text escaped against formulas. XLSX preserves these fields as text.

## Sessions, privacy and preferences

File → Save session, or Ctrl+S, writes .pivision with selection, crops, regions, decisions and adjustments. A dot beside Save session indicates unsaved changes. File → Open session resumes the work; Ctrl+O opens sources.

A session references sources without embedding them. Keep files available at their saved paths. Resuming revalidates required work; a changed source may require preparation and decision review.

File → New session starts another job after a discard confirmation when required. Undo and Redo correct changes. Saving a session does not create the ZIP; exporting does not replace saving the session.

Preferences contains language and theme. Help follows the selected language. Under Privacy, Disable disk cache (RAM only) avoids automatic disk caching; Clear OCR cache removes stored recognition for regeneration when needed.

Cache actions do not remove explicitly saved sources, sessions or packages. Image processing and text recognition run locally.

## Troubleshooting

### Rejected file or missing source

Check format and the single-document/image-batch rule. Split multi-frame TIFF and use raster media for Word vector figures. If a session source is missing, restore its saved path or start a job with the available source; the session does not contain the document.

### Slow, interrupted or failed OCR

Select only necessary screens and follow the focused screen. Read progress before requesting another analysis. Cancel keeps completed work; Resume preparation or Try again recovers pending work. If a component is missing, extract the complete package again and check the message.

### A reading, color or triangle remains, or a symbol was cut

Compare with the source at 100%. Check box, type, decision and associations. Correct or rerun local OCR for the reading. For static content, use Preserve region over everything that must remain intact. Undo an incorrect decision and check the new preview.

### Blocked export, empty workbook or old result

Read the blocker and use Review issue; confirm only verified removals. For missing tags, check that analysis finished and identifiers appear in Original tags. Correct classification or associations. Check the exported batch and open Tags.xlsx from the new ZIP rather than an earlier result.

### The app does not start on Windows

Check unblocking and supporting files next to the executable. For an installation, check its shortcut and version in Help → About. For support, provide version, step, error and whether the demo reproduces it; share source material through the appropriate internal channel.

## Keyboard and mouse

Shortcuts follow focus and operation availability. While typing, check focus before acting on regions.

- Ctrl+O: add source files.
- Ctrl+S: save session.
- Ctrl+Z: undo; Ctrl+Y or Ctrl+Shift+Z: redo.
- Ctrl+Enter: run the current step's primary action.
- F1: open or close the guide. Esc or Close: leave help.
- Ctrl+F in help: focus the guide search.
- Ctrl+0 on images: fit to available space.
- Ctrl+wheel: zoom at the cursor.
- Space+drag or middle button: pan.
- Alt+← / Alt+→ or PgUp / PgDn: navigate selected screens in Crop/Review.
- Alt+↑ / Alt+↓ in element review: navigate review items.
- Alt+K / Alt+R in element review: keep or confirm permitted removal.
- Ctrl or Shift when selecting regions: extend selection.
- Delete: remove a review region; Ctrl+Z undoes it.
