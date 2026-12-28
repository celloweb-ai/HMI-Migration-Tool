# HMI Migration Tool — User guide

In version 4.1.9, compare the normalized image with the original before exporting. Check engineering units, outlines, valve badges and pump indicators. Tags.xlsx retains the original readings linked to tags.

## Start here

HMI Migration Tool prepares synoptic backgrounds for rebuilding objects in PI Vision. The workflow has four steps: Select screens → Crop display → Review → Export.

Default cleanup is automatic and preserves geometry, static identifiers, outlines and units. The default output profile is 3072 × 1806 px, preserving proportions. Each screen receives a lossless PNG and an optional quality-100 JPG. The ZIP includes Tags.xlsx.

### Your first package

1. Choose Add files and select only the screens you intend to migrate.
2. Open Crop, check each screen and include the display title.
3. Click Confirm crops. Preparation starts automatically; follow OCR progress and the comparisons that become ready.
4. In Review, inspect Original and Normalized in Two panels. Use Show review when an issue needs inspection or correction.
5. Choose Validate and continue or Continue with warnings. Check the Export summary, click Export ZIP and choose a destination.

Source files are preserved. Save a session before closing or starting another job to resume your crops and analysis corrections.

## Install and prepare

Use the MSI/EXE installer or the complete portable folder. For the portable app, run HMI_Migration_Tool.exe together with its supporting files. The OCR components are included in the package.

### ZIP downloaded on Windows

Before extracting, open the ZIP's Properties, select Unblock if offered, and apply. The PowerShell alternative is below; replace package.zip with the downloaded filename.

~~~powershell
Unblock-File -LiteralPath '.\package.zip'
~~~

Extract the ZIP and run Desbloquear.cmd in the extracted folder. This helper unblocks package files without changing global Windows policies.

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
- Automatic station cleanup removes confirmed supervisory bars and borders while preserving the title. Check the framing in the comparison.

The crop is freeform. The app fits content into the chosen canvas without stretching it.

After checking selected screens, click Confirm crops. This validates crops, opens review and automatically starts batch preparation.

## Automatic preparation

The focused screen has priority. Review each ready comparison while the rest continues in the background. Progress reports the ready count and actual phase.

- Recognizing text (OCR): the app is reading source text.
- Reusing OCR: a compatible recognition result is available.
- Preparing comparison: the normalized image and its protections are being calculated.

During active OCR, the red indicator pulses and the progress bar follows completed work and the actual phase. Going back and forward with unchanged crops reuses valid analysis. Correcting a region refreshes the preview; a changed source or crop may require analysis of the affected screen.

Cancel preserves completed results. Use Resume preparation or Try again when offered. Cancellation occurs between processing calls; an active call may need to finish.

If a screen fails, read its error before retrying. Reanalyze recovers missing, stale or failed analysis; you do not need to start OCR manually after Confirm crops.

## 3. Review

Entering this step opens Two panels with Original and Normalized side by side and the review sidebar collapsed. This also applies when returning to the step or resuming a session in Review. Use Show review to open the sidebar. When an issue needs attention, this command pulses; opening an item displays its details and highlights its source location.

Compare each selected display with the original. Cleanup removes confirmed numeric readings and the dynamic indicators M, M*, SBY and DTY. **MOS, ASUO and MSUO** boxes retain their labels and full outlines, including the top edge. Cleanup removes active highlights and countdowns. Check these boxes when opening an older session too.

In identified level-limit tables, numbers are removed while row identifiers, equality signs, units and grid lines remain. Identified TRIP MULTIPLIER and STANDBY SELECTOR panels have their variable fields cleared while headings, captions and frames remain. Recognized equipment references in these fields remain in the tag inventory.

Check that each pump indicator letter is in its original position. Also check the display title and module label after the station controls are removed.

Compound fields require proven numeric geometry or source-ink separation. When safe separation is unavailable, removal is blocked for analysis correction. Tags, static identifiers and Protect regions retain priority.

### Header, queue and editor

The header identifies the current screen, its preparation, current quality and batch progress. Review a ready screen while others continue preparing. Warnings on other screens appear separately. Further analysis can reveal new problems. No automatic warnings does not certify complete OCR coverage or replace visual inspection. Outdated quality is not an approval.

- This screen's issues combines source, preparation, recognition and quality problems. Guidance appears before the items and explains what to check. With no issues, issue navigation disappears: check the normalized image and continue. View detected elements is a secondary inspection; Back to issues returns to the exceptions.
- The scope is always This screen. Previous and Next, with the item counter, appear only when there is more than one issue. Alt+Up/Down works while the queue has focus. Use the screen arrows to review another display. Batch validation still checks all selected screens.
- Click the queue to open an existing occurrence. It blinks on the original and is framed automatically. Pixel findings without OCR occurrences also have a destination when evidence is available. A global cause without a location opens the comparison; no arbitrary box is invented.
- An uncertain optional association can remain blank. It neither blocks export by itself nor authorizes pixel removal.
- View tags opens a temporary view. Back to review preserves context. Diagnostics, What is preserved? and Station rules are under Help.

Use the queue to correct analysis exceptions. Automatic protections and protections from older sessions remain in effect.

The background leaves room for data that the team will add in PI Vision. An empty field does not establish that equipment is off, a tank is empty or an alarm is inactive. Cleanup lightens recognized dynamic fills and retains fixed text, outlines, graduations and units.

## Compare and edit regions

Two panels shows original and normalized images side by side. Comparison aligns the layers and provides an in-image divider. Sync zoom is the default; percentages can differ because the original page and output canvas have different dimensions. Use + and −, 100%, Fit and enlarge. Ctrl+wheel zooms at the cursor; Space+drag or the middle button pans. In Comparison, drag the background to pan and the divider to reveal before/after.

Review has no image selection, drawing, region creation or new manual protection tools. Use the issue navigator to locate and correct existing analysis. The blinking highlight is a UI overlay and never enters normalized or exported pixels. OCR completion opens the two panels automatically; Comparison remains available.

### Correct an item

1. Use Show review, open an occurrence from the queue, or navigate with Previous and Next. The original blinks at its location; coordinate entry is unnecessary.
2. Check the text, recognized type and planned treatment. **Correct classification** expands the options only when the type is wrong. Correct recognition only when needed.
3. Split value and unit previews the number to remove and the unit to preserve. Without safe proof, no pixels are erased.
4. Recognize text in this region supports an existing reading with empty text and no numeric confirmation. Its result enters the draft and cannot replace a newer edit.
5. **Inventory links · optional** lets you check Tag, Unit and reading role. This section starts collapsed. Optional uncertain links may stay blank; changing a link alone does not confirm pixel removal.
6. Accept analysis confirms static content. Remove applies the planned treatment to a reading or dynamic status. Remove residue neutralizes only the proven chromatic component located by QA. These actions recalculate preview and quality. Use View detected elements to inspect treated items, shown in a different color. Undo reverses a decision.

Edits stay in a draft until confirmed. Discard edit cancels it and Back to list returns to the queue. Drafts do not enter sessions, inventories or the ZIP. Leaving an altered draft offers confirmation, discard or continued editing. Deleting an annotation is not offered as a substitute for removing image residue.

## Automatic image treatment

The preview, PNG and JPG use only white, black and shades of gray, including older sessions with colored backgrounds. The original remains available for comparison. MOS, ASUO, MSUO, UCP and LCP plates retain dark lettering on light gray. QA checks the final colors and uses the original to verify residues and outlines.

When A and R appear above O, the letters sit directly on the background without boxes or dark fills. When U and R appear above O, check that the unused position stays empty. PSD, ESD and HIPPS badges retain black lettering on light gray. Check all four edges of each PSD badge and its connection to the valve.

Cleanup removes **L, LL, H and HH** when their position beside a readout, the tag, the reading, the frame and the priority symbol confirm an active alarm indication. These letters remain in fixed limits, captions and units. When in doubt, compare the full indicator with the original capture.

For SET @, the program keeps the label and unit and removes confirmed live readings. A printed lift pressure next to a complete PSV tag may be an engineering annotation. The same applies to a setting next to BASE LINE linked to a single PCV. Check the context before correcting the analysis.

The app clears recognized states in dedicated fields, including NORMAL, ACTVTD, ALARM, STOP, DISABLE and N_AVAILABLE. When an equipment ID in a SEQ STATUS field ends with the separate word TRIPPED, only TRIPPED is removed. The field label, equipment ID and outline remain. Cleanup also removes exclamation indicators and recognized CTRL station selectors outside the header.

Preparation does not require choosing modes, alarms or units. Dark fills become light only when shape and context prove the component; proximity to a tag does not authorize erasing another symbol. Outlines, text, pipes, units and Protect regions remain preserved.

The v12 model automatically assists neutral fill lightening. It is embedded in the executable; there is no model file to install or setting to choose. OCR remains responsible for recognizing tags, values and units. Compatible results are reused during review and export. If preparation fails, use Try again on the affected screen; export waits for valid preparation.

Older sessions revalidate analysis under the current pipeline version. Preferences or choices conflicting with automatic policy are migrated; legacy unit-removal settings cannot erase units.

### Batch adjustments and station rules

Under Batch adjustments, Treat degraded image uses a conservative 15% strength. The background gray shade can be customized. Experiment on the focused screen: moving the shade control does not reprocess the batch. Apply to batch (N) shows the scope and confirms one revision and one undo operation. Discard preview restores confirmed background, contrast and adjustments.

Restore appearance affects draft filters and background while preserving crops, OCR, corrections and station rules. Confirm it to apply. Active legacy adjustments are identified; inspect appearance when resuming an older session.

Under Help → Station rules, enter exact text or a prefix with a trailing asterisk, one rule per line. A wildcard alone, more than 64 rules or more than 4,096 characters are rejected in full. Check candidates in batch uses the processing engine's identification conditions and lets you inspect candidates. Check an identifier misclassified as a label before confirming; tags, protections and preserved manual annotations are excluded by the engine. Rules belong to this project. Restore station rules is separate from Restore appearance.

Hover over buttons, icons and fields for contextual help. Disabled controls also explain their function and prerequisites. F1 opens the guide with its index and search.

Prefer a sharp source: enlargement or treatment cannot recover details absent from the document.

## 4. Export and check the package

In the Export step, check the batch summary and choose Export ZIP. Screens with QA findings or pending regions are included in the ZIP. The export report lists the warnings. To inspect them first, return to Review and choose Review warnings.

QA checks dimensions, protected areas, outlines and residual pixels. Exporting keeps the findings and does not approve any additional pixel removal. Check the warnings before deployment.

Complete preparation first. Recheck source files, crops and recognition if the application requests validation. Correct any active request to erase an unverified numeric mask. Choose the ZIP name and folder. Cancelling the destination returns to review. Choose a new name if the destination already exists.

### ZIP contents

- The displays/ folder contains a lossless PNG for each exported screen. By default, it also includes a JPG at quality 100. To export only the PNG images and workbook, select Omit the lossy JPG copy.
- Tags.xlsx: tags, original readings, units, coordinates and corresponding image filenames.
- Images default to 3072 × 1806 px, preserving proportions and adding margins when needed. Select **Omit the lossy JPG copy** in Batch adjustments for PNG and workbook only.

PNG preserves the pixels of the normalized preview. JPG uses lossy compression even at quality 100. Choose PNG to preserve text and fine lines.

Before saving, the app opens the temporary ZIP and checks the images, the worksheets in Tags.xlsx and the links between workbook entries and images. If this check fails, read the message and address the cause before trying again. Package verification is independent of review warnings.

Check the count and destination in the report. For Partial export, inspect failures: the ZIP does not represent every selected screen. Correct the issues and export under another name. Open destination folder shows where it was saved.

After a review change, an earlier result is marked as historical. Export again to obtain a package reflecting the current analysis.

## Tags and inventory

Tags.xlsx is mandatory in the ZIP. Its Tags sheet provides occurrences eligible under final geometry, including literal tags without normalization, screen, associated original reading and unit, normalized and pixel position/size, and PNG/JPG filenames. Original readings remain in the workbook after removal from the image. Normalized coordinates use 0 to 1 and refer to the final canvas.

A tag can have several occurrences. Reading or unit fields may be empty without a unique confirmed association. Check Inventory association to correct the link.

For spreadsheet editing of regions or integration, use File → Inventory → Export inventory… as UTF-8 CSV, XLSX or JSON. This editable inventory differs from Tags.xlsx.

Use Import inventory… within the same review. Use the inventory to correct analysis and final coordinates, either normalized or in pixels; when changing both representations, they must agree. Units and static identifiers cannot be reclassified for removal. Decision fields obey automatic policy. Preserve identities, revision, source signature, source_* fields and the geometry field. Do not reuse rows from deleted regions. Re-export incompatible older inventories. A rejected import does not partially apply changes.

The unit, value and policy_action fields are derived and for reference only: editing them does not change the review. Correct associations in Inventory links · optional. In CSV, preserve text_encoding; this marker safely restores text escaped against formulas. XLSX preserves these fields as text.

## Sessions and recovery

File → Save session, or Ctrl+S, writes .pivision with selection, crops, regions, associations and corrections. A dot beside Save session indicates unsaved changes. File → Open session resumes the work; Ctrl+O opens sources.

A session references sources without embedding them. Keep files available at their saved paths. Resuming revalidates required work; a changed source may require preparation and analysis review.

File → New session starts another job after a discard confirmation when required. Undo and Redo correct changes. Saving a session does not create the ZIP; exporting does not replace saving the session.

## Preferences and local storage

In Preferences → Language, select Português (Brasil) or English (US). Menus and help switch immediately. The app saves your choice for the next session. Document text, tags and units stay in their original language.

You can also change the theme and local storage settings in Preferences. Actions that need your input have a pulsing outline. The OCR indicator and selected occurrence also pulse. To see an explanation, hover over a control, use Tab to focus its question mark or click the question mark. Escape dismisses help before leaving the editor.

Under Preferences → Local storage, Disable disk cache (RAM only) retains OCR and thumbnail temporaries in memory. These temporaries are lost when the app closes. Clear OCR cache removes recognition stored in RAM and on disk; a later analysis may need to run it again. It does not delete sources, sessions or ZIPs, or undo a saved review.

Review warnings opens the list of findings. Continue with warnings lets you proceed to the export summary with pending items. Continue to export appears after batch validation. Collapse review enlarges the images; Show review restores the panel without losing context.

### Document privacy

Image processing and text recognition run locally. Sessions and packages are written to the destinations selected by the operator. Storage controls manage temporary results; they are not document sharing settings.

## Troubleshooting

### Rejected file or missing source

Check format and the single-document/image-batch rule. Split multi-frame TIFF and use raster media for Word vector figures. If a session source is missing, restore its saved path or start a job with the available source; the session does not contain the document.

### Slow, interrupted or failed OCR

Select only necessary screens and follow the focused screen. Read progress before requesting another analysis. Cancel keeps completed work; Resume preparation or Try again recovers pending work. If a component is missing, extract the complete package again and check the message.

### A reading, color or triangle remains, or a symbol was cut

Compare with the source at 100%. Check box, type, confirmation and associations. Correct or rerun local OCR for the reading. For static content, check its existing classification; automatic and legacy protections remain effective. Undo an incorrect correction and check the new preview.

### Blocked export, empty workbook or old result

Check the error message and the source and destination files. QA warnings allow export. For missing tags, check that analysis finished and identifiers appear in View tags. Correct classification or associations. Check the exported batch and open Tags.xlsx from the new ZIP rather than an earlier result.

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
- Alt+↑ / Alt+↓ with the queue focused: navigate issues within the current scope.
- Enter in the queue: open the occurrence. Tab: move between fields without applying.
- Esc: cancel a drag or exit the mode; decide about a changed draft before closing it.

## Review and export

Use `--inspect inspection --page 1 --ocr-reference reference.json source.pdf` to check a separate list of expected occurrences. A sample or an absent list cannot establish full coverage. The `normalization_verified` field in `quality.json` requires a complete reference, a unique match for each required occurrence, no unexpected removals, and a passing inspection. QA warnings remain visible during export. See the [reference format](COBERTURA_OCR.md).

Choose an output size in the review settings. Older projects retain 3072 × 1806 until you choose a different size. Approve the review again after changing the size or source. Save at the export step before running `HMI_Migration_Tool.exe --session review.pivision --export approved.zip`. The workbook includes the original Tags sheet and an Ocorrências sheet linking each row to its tag and readout identifiers.

On a composite PDF page, choose **Suggest figure crop** to preview the dominant raster area. Check notes and other displays outside the proposed bounds. Undo restores the previous crop. The 1908 × 1032 display area and the 1920 × 1200 monitor are separate presets.

Search associations by text or #UID. Assign PV or SP only when the engineering source establishes the reading role. The companion sheet retains its first four columns and adds the unit UID and the optional role. The CLI returns QA findings in warnings and counts the affected screens in qa_warning_screens. The inspection command still reports failed QA checks. Investigate all reported regions and compare the final files before deployment.
