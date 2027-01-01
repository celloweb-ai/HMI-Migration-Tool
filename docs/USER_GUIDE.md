# HMI Migration Tool — User guide

In version 4.1.14, compare the normalized image with the original before exporting. Check engineering units, outlines, valve badges and pump indicators. Tags.xlsx retains the original readings linked to tags.

## Start here

HMI Migration Tool prepares synoptic backgrounds for rebuilding objects in PI Vision. Follow the four steps in order. **Select screens → Crop → Review → Export**.

Default cleanup is automatic and preserves geometry, static identifiers, outlines and units. The default output profile is 3072 × 1806 px, preserving proportions. Each screen receives a lossless PNG and an optional quality-100 JPG. The ZIP includes Tags.xlsx.

### Your first package

1. Choose Add files and select only the screens you intend to migrate.
2. Open Crop, check each screen and include the display title.
3. Click Confirm crops. Preparation starts automatically; follow OCR progress and the comparisons that become ready.
4. In Review, inspect Original and Normalized in Two panels. Use Show review when an issue needs inspection or correction.
5. If Review blocker appears, correct the indicated removal request and wait for the new check. Once validation allows you to proceed, check the Export summary, click Export ZIP and choose a destination.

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
- To find text in a PDF or DOCX, type in **Search document:** and press Enter. Use **← Previous** and **Next match →** to move between results. The name filter narrows the list by filename.
- Inspect thumbnails. Double-clicking selects a card and opens cropping; enlargement controls let you examine the source.
- Return to this step to change which screens will be exported.

A rejected import preserves the current project. When replacing unsaved work, choose save, discard or cancel as prompted.

## 2. Crop

Choose **Suggest crop** for the current screen. For a PDF, the suggestion uses the main figure. For an image or DOCX file, the app looks for the display border. Check that the whole synoptic and its title are included and that document logos, stamps and margins are outside the crop. Adjust the edges if needed. Ctrl+Z undoes the last adjustment.

With one PDF page selected, **Detect display border** gives you another way to frame the display. With multiple screens selected, **Detect display borders in batch** looks for the border on each screen. This can replace previous crops. Check each screen before confirming.

### Correct the crop

- Drag the corner or edge handles on the image. Use the magnifier to check the boundary.
- Use full page restores the source framing when it is already suitable or you need to start again.
- **Copy crop to selected screens** applies the same proportional crop. Check pages with different sizes or layouts.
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

**Cancel** preserves completed results. The current operation may need to finish before processing stops. Choose **Resume preparation** in the bottom bar to continue, even with the review panel collapsed. During preparation, choose **Validate after preparation** to start validation when the batch is ready.

If preparation fails, read the message, correct the cause and choose **Try again** on the affected screen. **Confirm crops** starts OCR automatically when needed.

## 3. Review

Review opens with the sidebar collapsed and Two panels showing Original and Normalized side by side. This also applies when returning to this step or resuming a session. Choose Show review to open the sidebar and Collapse review for more image space.

Compare each selected display with the original. Cleanup removes confirmed numeric readings and the dynamic indicators M, M*, SBY and DTY. **MOS, ASUO and MSUO** boxes retain their labels and full outlines, including the top edge. Cleanup removes active highlights and countdowns. Check these boxes when opening an older session too.

In identified level-limit tables, numbers are removed while row identifiers, equality signs, units and grid lines remain. Identified TRIP MULTIPLIER and STANDBY SELECTOR panels have their variable fields cleared while headings, captions and frames remain. Recognized equipment references in these fields remain in the tag inventory.

Check that each pump indicator letter is in its original position. Also check the display title and module label after the station controls are removed.

The app can separate a reading from its unit only when it can locate the digits in the source. Tags, static identifiers and protected areas take priority. If the number and unit share one box, inspect the proposed separation before requesting removal.

### Navigating review

The header identifies the current screen. You can review a comparison while the other screens are still being prepared. Progress and warnings for other screens refer to the batch. Inspect the image even when the automatic checks report no warnings.

- Issues on this screen shows separate counts for decisions and technical warnings. Multiple reasons to check the same region appear together.
- Select a decision to locate it on the original image. When there are several decisions, Previous and Next appear only in the available directions. Use Alt+Up or Alt+Down while the queue or the Recognized text field has focus. If you have an unsaved edit, choose what to do with it before changing items. To change screens, use the arrows beside the screen number.
- Technical warnings describe issues with no available image decision. Read the guidance. If preparation fails, address the cause and choose Try again.
- View detected elements opens the list of regions within the crop, including treated items. Back to issues returns to the current screen’s decisions.
- **View tags** opens a temporary view. Choose **Return to review** to close it. Diagnostics, What is preserved? and Station rules are under Help.

Validation covers all selected screens. Automatic protections and protections from older sessions remain in effect.

The background leaves room for data that the team will add in PI Vision. An empty field does not establish that equipment is off, a tank is empty or an alarm is inactive. Cleanup lightens recognized dynamic fills and retains fixed text, outlines, graduations and units.

## Compare and edit regions

Two panels shows original and normalized images side by side. Comparison aligns the layers and provides an in-image divider. Sync zoom is the default; percentages can differ because the original page and output canvas have different dimensions. Use + and −, 100%, Fit and enlarge. Ctrl+wheel zooms at the cursor; Space+drag or the middle button pans. In Comparison, drag the background to pan and the divider to reveal before/after.

Locate regions in the review list. The blinking highlight on the original image helps you find the item and never appears in the ZIP. The image controls let you zoom and compare without drawing new regions or protections.

### Decide what stays in the image

1. Choose Show review and select the item. Check the highlighted area on the original and the same area on the normalized image.
2. In Correct analysis, check the recognized text and the expected result. If the type is wrong, open Correct classification. If you have just changed the type to Value, confirm the classification before separating the reading.
3. At the bottom of the panel, choose how the element should appear in the normalized image. Keep in image preserves the element. Remove from image clears the reading or dynamic status. Check that the number and unit are separate before removing the reading. Protected elements cannot be removed.
4. If QA locates a colored component, check what it represents. Use Keep in image for a fixed symbol or Remove from image for the indicated residue. The action applies only to that component.
5. Wait for the updated preview and QA results. Check the unit, frame and neighboring symbols. The list shows the decision for the treated item. Ctrl+Z undoes the change.

For an unconfirmed reading with empty text, use Recognize text in this region when available. Check the result in the draft before confirming.

Changes stay in a draft until confirmed. Discard edit cancels the draft and Back to list returns to the queue. Drafts are excluded from saved sessions, inventories and the ZIP. When you have unsaved edits, Undo and Redo offer two options. Continue editing to keep your draft or discard the edit to move through the history of confirmed changes.

When you reopen an item, check the applied decision. If it is correct, return to the list. The panel offers the opposite action only when the change is allowed.

### When Review blocker appears

An active request to erase a reading blocks export if the app cannot verify the digits or separate them from the unit. Choose Review blocker to open the affected item.

- To preserve the entire field, choose Keep in image. For a field containing 12.5 bar, both the number and the unit remain visible.
- To remove only 12.5, choose Separate reading and unit. Verify that the preview identifies 12.5 as the number and bar as the unit. Only then choose Remove from image, if available.
- If the app cannot locate the digits, check the text and type against the original. Preserve the entire field if the separation remains uncertain. Never delete the unit from the recognized text to force a removal.

Wait for the new check. If Review blocker still appears, open the indicated item and check the reason. Export depends on validation of the entire batch.

### Check inventory links

Under Inventory links · optional, check the tag, unit and role of each reading. Search by text or by # followed by the identifier. Assign PV or SP only if the documentation distinguishes the process variable from the setpoint. Leave uncertain optional links blank. Apply link updates the inventory and preserves the image decision.

If a reading disappears after recognition runs again, inspect the indicated link. Choose Discard link with missing reading only if the association is obsolete. This discards just that link and preserves the regions and other links. Ctrl+Z undoes the change.

## Automatic image treatment

The preview, PNG and JPG use only white, black and shades of gray, including older sessions with colored backgrounds. The original remains available for comparison. MOS, ASUO, MSUO, UCP and LCP plates retain dark lettering on light gray. QA checks the final colors and uses the original to verify residues and outlines.

When A and R appear above O, the letters sit directly on the background without boxes or dark fills. When U and R appear above O, check that the unused position stays empty. PSD, ESD and HIPPS badges retain black lettering on light gray. Check all four edges of each PSD badge and its connection to the valve.

The application preserves **L, LL, H and HH** wherever they appear in the original, including active alarms. Cleanup removes active highlights and dynamic states. Printed limits, captions, units and outlines remain in the image.

For SET @, the program removes the confirmed numeric value and keeps SET @ and the unit, including next to valve tags.

The app clears recognized states in dedicated fields, including NORMAL, ACTVTD, ALARM, STOP, DISABLE and N_AVAILABLE. When an equipment ID in a SEQ STATUS field ends with the separate word TRIPPED, only TRIPPED is removed. The field label, equipment ID and outline remain. Cleanup also removes exclamation indicators and recognized CTRL station selectors outside the header.

Preparation does not require choosing modes, alarms or units. Dark fills become light only when shape and context prove the component; proximity to a tag does not authorize erasing another symbol. Outlines, text, pipes, units and Protect regions remain preserved.

The v12 model automatically assists neutral fill lightening. It is embedded in the executable; there is no model file to install or setting to choose. OCR remains responsible for recognizing tags, values and units. Compatible results are reused during review and export. If preparation fails, use Try again on the affected screen; export waits for valid preparation.

Older sessions revalidate analysis under the current pipeline version. Preferences or choices conflicting with automatic policy are migrated; legacy unit-removal settings cannot erase units.

### Batch adjustments and station rules

In Batch adjustments, choose the output resolution. To change the background, select Customize background shade and adjust Gray shade. Inspect text and outlines in the current preview. Apply to batch (N) extends the change to the N selected screens. Discard preview restores the confirmed settings.

Restore appearance resets the draft’s visual settings while preserving crops, OCR, manual corrections and station rules. Check the appearance when resuming a session with older adjustments.

Under Help → Station rules, enter exact text or a prefix with a trailing asterisk, one rule per line. A wildcard alone, more than 64 rules or more than 4,096 characters are rejected in full. Check candidates in batch uses the processing engine's identification conditions and lets you inspect candidates. Click a result to highlight it in the original image without closing the draft rules. Check an identifier misclassified as a label before confirming; tags, protections and preserved manual annotations are excluded by the engine. Rules belong to this project. Restore station rules is separate from Restore appearance.

Hover over buttons, icons and fields for contextual help. Disabled controls also explain their function and prerequisites. F1 opens the guide with its index and search.

Prefer a sharp source: enlargement or treatment cannot recover details absent from the document.

## 4. Export and check the package

When preparation finishes, choose Validate and continue. If Review blocker appears, inspect the item in Review. If there are only warnings, choose Review warnings to inspect them or Continue with warnings to open the summary. Continue to export appears when the batch has already been validated.

QA checks dimensions, protected areas, outlines and residual pixels. A screen with a warning or a pending decision that preserves the item can be included in the ZIP if there are no blockers. The report retains the warnings. Review the image before operational use.

If QA confirms full or partial loss of a unit, damage to a static outline or a change to protected pixels, export is blocked for the entire batch. Compare the affected area with the original, correct the crop or removal that caused the damage and validate the batch again.

In Export, check the summary and choose Export ZIP. Check the folder and edit the suggested filename if needed. Choose an unused name to keep an earlier package. If the source or crop changed, complete the requested preparation and validation before exporting.

### ZIP contents

- The displays/ folder contains a lossless PNG for each exported screen and, by default, a quality-100 JPG copy.
- Tags.xlsx: tags, original readings, units, coordinates and corresponding image filenames.
- Images default to 3072 × 1806 px, preserving proportions and adding margins when needed. Select **Omit the lossy JPG copy** in Batch adjustments for PNG and workbook only.

PNG preserves the pixels of the normalized preview. JPG uses lossy compression even at quality 100. Choose PNG to preserve text and fine lines.

Before saving, the app opens the temporary ZIP and checks the images, the worksheets in Tags.xlsx and the links between workbook entries and images. If this check fails, read the message and address the cause before trying again. Package verification is independent of review warnings.

Check the count and destination in the report. For Partial export, inspect failures: the ZIP does not represent every selected screen. Correct the issues and export under another name. Open destination folder shows where it was saved.

After a review change, an earlier result is marked as historical. Export again to obtain a package reflecting the current analysis.

## Tags and inventory

Tags.xlsx is mandatory in the ZIP. Its Tags sheet provides occurrences eligible under final geometry, including literal tags without normalization, screen, associated original reading and unit, normalized and pixel position/size, and PNG/JPG filenames. Original readings remain in the workbook after removal from the image. Normalized coordinates use 0 to 1 and refer to the final canvas.

The column headers in **Tags.xlsx** and the sheet name **Ocorrências** follow a fixed Portuguese convention in every interface language. This keeps existing scripts compatible. When importing the workbook into another system, use the original sheet names **Tags** and **Ocorrências** and the exact column headers.

A tag can have several occurrences. Reading or unit fields may be blank if there is no unique confirmed association. To review the association, open Inventory links · optional for the corresponding reading.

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

Choose Review blocker for an unverified numeric removal request. If preparation failed, check the source and crop. For errors when saving, check the folder and filename. If tags are missing, open View tags, check the classification and links, then open Tags.xlsx from the most recent ZIP.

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
- With the queue or the Recognized text field in focus, Alt+↑ and Alt+↓ move between decisions on the current screen.
- Enter in the queue: open the occurrence. Tab: move between fields without applying.
- Esc: cancel a drag or exit the mode; decide about a changed draft before closing it.

## Review and export

On a composite PDF page, choose **Suggest crop** to preview the dominant image. Check notes and other displays outside the proposed bounds. Ctrl+Z restores the previous crop.

In **Batch adjustments**, choose the output size. The 1908 × 1032 display area and the 1920 × 1200 monitor are separate presets. Older projects retain 3072 × 1806 until you choose a different size. Validate the batch again after changing the size or source.

### Optional OCR coverage check

To compare a page against an independent list of expected occurrences, prepare a file in the [reference format](COBERTURA_OCR.md). From the application folder, run the following command in PowerShell with a new output folder.

~~~powershell
.\HMI_Migration_Tool.exe --inspect inspection --page 1 --ocr-reference reference.json source.pdf
~~~

Check `quality.json`. The `normalization_verified` field requires a complete reference, a unique match for each required occurrence, no unexpected removals, a passing inspection and an empty `ocr_coverage.material_unverified` list. This list identifies items that lack sufficient visual evidence. A sample or a missing reference cannot establish full coverage.

### Export a validated session

Save the session in **Export**. Use a new ZIP filename and run the command in the same environment.

~~~powershell
.\HMI_Migration_Tool.exe --session review.pivision --export approved.zip
~~~

Check `warnings` for QA findings and `qa_warning_screens` for the number of affected screens. Inspect the reported regions before deployment. In **Tags.xlsx**, each row in **Ocorrências** identifies a row in **Tags**, its PNG file, the tag, reading and unit IDs, and the optional PV or SP role.
