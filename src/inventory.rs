//! Round-trippable review inventory, separate from the mandatory Tags.xlsx in image ZIPs.
use crate::bounded_io::LimitedWriter;
use crate::{
    ingest,
    model::{BoxN, Kind, Page, Settings},
    processing::ImageGeometry,
};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_XLSX_EXPANDED: u64 = 128 * 1024 * 1024;
const MAX_ROWS: usize = 100_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub schema: u32,
    pub page_id: usize,
    pub region_id: usize,
    #[serde(default)]
    pub region_uid: u64,
    #[serde(default)]
    pub region_revision: String,
    pub screen: String,
    pub kind: Kind,
    pub text: String,
    pub unit: String,
    pub value: String,
    pub remove: bool,
    pub policy_action: String,
    #[serde(default)]
    pub requested_remove: Option<bool>,
    #[serde(default)]
    pub effective_kind: Option<Kind>,
    #[serde(default)]
    pub pixel_result: String,
    #[serde(default)]
    pub ocr_reclassified_from: Option<crate::model::ReviewChoice>,
    pub width: u32,
    pub height: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub x_px: u32,
    pub y_px: u32,
    pub w_px: u32,
    pub h_px: u32,
    pub source_x: f32,
    pub source_y: f32,
    pub source_w: f32,
    pub source_h: f32,
    pub source_hash: String,
    /// Reconstructs the coordinate frame used by this export even if settings later change.
    pub geometry: String,
}

fn image_hash(image: &image::DynamicImage) -> String {
    let mut hash = Sha256::new();
    hash.update(b"hmi-review-inventory-v1\0");
    hash.update(image.width().to_le_bytes());
    hash.update(image.height().to_le_bytes());
    hash.update(image.as_bytes());
    format!("{:x}", hash.finalize())
}

fn cancelled(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "Inventário cancelado");
    Ok(())
}

fn check_sources(pages: &[Page], cancel: &AtomicBool) -> Result<()> {
    for page in pages {
        cancelled(cancel)?;
        ensure!(
            !page.needs_ocr(),
            "{}: execute o OCR e revise a página antes de exportar o inventário",
            page.label
        );
    }
    Ok(())
}

pub fn collect(
    pages: &[Page],
    settings: &Settings,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, usize, String),
) -> Result<Vec<Row>> {
    check_sources(pages, cancel)?;
    let settings = settings.operational();
    let mut rows = Vec::new();
    let mut budget = MAX_BYTES as usize;
    for (index, input_page) in pages.iter().enumerate() {
        let mut normalized = input_page.clone();
        normalized.apply_operational_policy();
        let page = &normalized;
        cancelled(cancel)?;
        progress(index, pages.len(), format!("Inventário · {}", page.label));
        cancelled(cancel)?;
        let version = page.source.version()?;
        ensure!(
            Some(version) == page.analysis_source_version,
            "A origem mudou durante a exportação do inventário"
        );
        let original = ingest::load_native(&page.source)?;
        let hash = image_hash(&original);
        // Use the same disposable render roles and final pixel checks as the
        // preview. Keep the raw region IDs/revisions for round-trip editing.
        let (frame, _) = crate::processing::render_operational(&original, page, &settings);
        cancelled(cancel)?;
        let actions =
            crate::processing::AppliedActions::new(page, &settings, &frame.qa, &frame.geometry);
        let frame_geometry = frame.geometry;
        let safety_records = frame.safety_records;
        let geometry = serde_json::to_string(&frame_geometry)?;
        let occurrences = crate::review::occurrences(page);
        let mut associations = HashMap::new();
        for occurrence in &occurrences {
            // A Value row keeps its own readout. A shared Tag never invents
            // a unique value; the separate occurrence workbook expands 1:N.
            for region_id in [Some(occurrence.value), occurrence.tag]
                .into_iter()
                .flatten()
            {
                associations
                    .entry(region_id)
                    .and_modify(|entry| *entry = None)
                    .or_insert(Some(occurrence));
            }
        }
        let records: HashMap<_, _> = safety_records.iter().map(|r| (r.uid, r)).collect();
        for (region_id, region) in page.regions.iter().enumerate() {
            let Some(rect) = frame_geometry.map_rect(region.rect) else {
                continue;
            };
            let (x0, y0, x1, y1) = rect.to_pixel_rect(settings.size().0, settings.size().1);
            cancelled(cancel)?;
            let association = associations.get(&region_id).copied().flatten();
            let applied = actions
                .0
                .get(&region.uid)
                .context("Ação da região ausente")?;
            let action = records
                .get(&region.uid)
                .map_or(applied.policy_action, |r| r.action);
            let unit = association
                .and_then(|o| o.unit)
                .map_or("", |i| page.regions[i].text.as_str());
            let value = association.map_or("", |o| page.regions[o.value].text.as_str());
            ensure!(rows.len() < MAX_ROWS, "Inventário excede 100.000 regiões");
            let required = geometry.len()
                + page.label.len()
                + region.text.len()
                + hash.len()
                + unit.len()
                + value.len()
                + std::mem::size_of::<Row>();
            budget = budget
                .checked_sub(required)
                .context("Inventário excede 32 MiB")?;
            rows.push(Row {
                schema: 2,
                region_uid: region.uid,
                region_revision: region.revision(),
                page_id: page.id,
                region_id,
                screen: page.label.clone(),
                kind: region.kind,
                text: region.text.clone(),
                unit: unit.to_owned(),
                value: value.to_owned(),
                remove: applied.remove,
                policy_action: action.into(),
                requested_remove: Some(region.remove),
                effective_kind: Some(applied.kind),
                pixel_result: applied
                    .proof
                    .map(|result| {
                        serde_json::to_value(result)
                            .map(|v| v.as_str().unwrap_or_default().to_owned())
                    })
                    .transpose()?
                    .unwrap_or_default(),
                ocr_reclassified_from: applied.reclassified_from,
                width: settings.size().0,
                height: settings.size().1,
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
                x_px: x0,
                y_px: y0,
                w_px: x1 - x0,
                h_px: y1 - y0,
                source_x: region.rect.x,
                source_y: region.rect.y,
                source_w: region.rect.w,
                source_h: region.rect.h,
                source_hash: hash.clone(),
                geometry: geometry.clone(),
            });
            ensure!(rows.len() <= MAX_ROWS, "Inventário excede 100.000 regiões");
        }
        ensure!(
            page.source.version()? == version,
            "A origem mudou durante a exportação do inventário"
        );
    }
    ensure!(!rows.is_empty(), "Nenhuma região no inventário selecionado");
    check_sources(pages, cancel)?;
    Ok(rows)
}

fn raw_csv_bytes(rows: &[Row], cancel: &AtomicBool) -> Result<Vec<u8>> {
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(LimitedWriter::new(Vec::new(), MAX_BYTES));
    for row in rows {
        cancelled(cancel)?;
        writer.serialize(row)?;
    }
    Ok(writer
        .into_inner()
        .map_err(|e| e.into_error())?
        .into_inner())
}

const CSV_ENCODING: &str = "hmi-apostrophe-v1";
fn text_column(name: &str) -> bool {
    matches!(name, "screen" | "text" | "unit" | "value" | "policy_action")
}
fn escape_spreadsheet_text(value: &str) -> String {
    if value.starts_with('\'')
        || value.starts_with(['\t', '\r', '\n'])
        || value.trim_start().starts_with(['=', '+', '-', '@'])
    {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}
fn spreadsheet_csv_bytes(rows: &[Row], cancel: &AtomicBool) -> Result<Vec<u8>> {
    let raw = raw_csv_bytes(rows, cancel)?;
    let mut reader = csv::Reader::from_reader(raw.as_slice());
    let headers = reader.headers()?.clone();
    let mut extended = headers.clone();
    extended.push_field("text_encoding");
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(LimitedWriter::new(Vec::new(), MAX_BYTES));
    writer.write_record(&extended)?;
    for record in reader.records() {
        cancelled(cancel)?;
        let record = record?;
        let mut fields: Vec<_> = record
            .iter()
            .enumerate()
            .map(|(i, value)| {
                if text_column(&headers[i]) {
                    escape_spreadsheet_text(value)
                } else {
                    value.to_owned()
                }
            })
            .collect();
        fields.push(CSV_ENCODING.into());
        writer.write_record(fields)?;
    }
    Ok(writer
        .into_inner()
        .map_err(|e| e.into_error())?
        .into_inner())
}

#[cfg(test)]
pub fn encode(rows: &[Row], extension: &str) -> Result<Vec<u8>> {
    encode_checked(rows, extension, &AtomicBool::new(false))
}

fn encode_checked(rows: &[Row], extension: &str, cancel: &AtomicBool) -> Result<Vec<u8>> {
    cancelled(cancel)?;
    ensure!(
        !rows.is_empty() && rows.len() <= MAX_ROWS,
        "Inventário vazio ou excessivo"
    );
    let mut preflight = LimitedWriter::new(std::io::sink(), MAX_BYTES);
    serde_json::to_writer(&mut preflight, rows)?;
    match extension.to_ascii_lowercase().as_str() {
        "json" => {
            let mut output = LimitedWriter::new(Vec::new(), MAX_BYTES);
            serde_json::to_writer_pretty(&mut output, rows)?;
            Ok(output.into_inner())
        }
        "csv" => spreadsheet_csv_bytes(rows, cancel),
        "xlsx" => {
            let csv = raw_csv_bytes(rows, cancel)?;
            let mut reader = csv::Reader::from_reader(csv.as_slice());
            let headers = reader.headers()?.clone();
            let mut estimated = LimitedWriter::new(std::io::sink(), MAX_BYTES);
            for record in reader.records() {
                cancelled(cancel)?;
                for text in record?.iter() {
                    ensure!(
                        text.encode_utf16().count() <= 32767,
                        "Texto excede o limite de célula XLSX"
                    );
                    let charge = (text.len() as u64).saturating_mul(6).saturating_add(96);
                    ensure!(
                        charge <= estimated.remaining(),
                        "Conteúdo XLSX excede 32 MiB; exporte um lote menor"
                    );
                    // Charge without allocating an escaped duplicate of the cell.
                    let block = [0u8; 4096];
                    let mut remaining = charge;
                    while remaining > 0 {
                        let n = remaining.min(block.len() as u64) as usize;
                        estimated.write_all(&block[..n])?;
                        remaining -= n as u64;
                    }
                }
            }
            let mut reader = csv::Reader::from_reader(csv.as_slice());
            let _ = reader.headers()?;
            let mut workbook = rust_xlsxwriter::Workbook::new();
            let sheet = workbook.add_worksheet();
            sheet.set_name("Inventory")?;
            sheet.set_freeze_panes(1, 0)?;
            let header = rust_xlsxwriter::Format::new().set_bold();
            for (column, text) in headers.iter().enumerate() {
                sheet.write_string_with_format(0, column as u16, text, &header)?;
            }
            for (index, record) in reader.records().enumerate() {
                cancelled(cancel)?;
                for (column, text) in record?.iter().enumerate() {
                    ensure!(
                        text.encode_utf16().count() <= 32767,
                        "Texto excede o limite de célula XLSX"
                    );
                    let key = &headers[column];
                    if matches!(
                        key,
                        "schema"
                            | "region_id"
                            | "width"
                            | "height"
                            | "x"
                            | "y"
                            | "w"
                            | "h"
                            | "x_px"
                            | "y_px"
                            | "w_px"
                            | "h_px"
                            | "source_x"
                            | "source_y"
                            | "source_w"
                            | "source_h"
                    ) {
                        sheet.write_number(
                            index as u32 + 1,
                            column as u16,
                            text.parse::<f64>()?,
                        )?;
                    } else {
                        sheet.write_string(index as u32 + 1, column as u16, text)?;
                    }
                }
            }
            sheet.autofilter(0, 0, rows.len() as u32, headers.len() as u16 - 1)?;
            sheet.set_column_range_width(0, headers.len() as u16 - 1, 16.)?;
            sheet.set_column_width(5, 32.)?;
            // Integrity metadata remains available for lossless import without dominating the sheet.
            sheet.set_column_hidden(headers.len() as u16 - 2)?;
            sheet.set_column_hidden(headers.len() as u16 - 1)?;
            let mut output = LimitedWriter::new(std::io::Cursor::new(Vec::new()), MAX_BYTES);
            cancelled(cancel)?;
            workbook.save_to_writer(&mut output)?;
            cancelled(cancel)?;
            Ok(output.into_inner().into_inner())
        }
        _ => anyhow::bail!("Formato de inventário: use CSV, XLSX ou JSON"),
    }
}

fn parse_csv(bytes: &[u8]) -> Result<Vec<Row>> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    let mut reader = csv::Reader::from_reader(bytes);
    let headers = reader.headers()?.clone();
    let markers: Vec<_> = headers
        .iter()
        .enumerate()
        .filter(|(_, name)| *name == "text_encoding")
        .map(|(i, _)| i)
        .collect();
    ensure!(markers.len() <= 1, "Marcador de CSV duplicado");
    let marker = markers.first().copied();
    let filtered: csv::StringRecord = headers
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != marker)
        .map(|(_, v)| v)
        .collect();
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record?;
        if let Some(marker) = marker {
            ensure!(
                record.get(marker) == Some(CSV_ENCODING),
                "Codificação de texto CSV desconhecida"
            );
        }
        let values: Vec<_> = record
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != marker)
            .map(|(i, v)| {
                if marker.is_some() && text_column(&headers[i]) {
                    v.strip_prefix('\'').unwrap_or(v)
                } else {
                    v
                }
            })
            .collect();
        let row = csv::StringRecord::from(values).deserialize(Some(&filtered))?;
        rows.push(row);
        ensure!(rows.len() <= MAX_ROWS, "Inventário excede 100.000 regiões");
    }
    Ok(rows)
}

// Exercise the decompressor and its CRC checks even for members Calamine skips.
// Limit the bytes actually produced across the whole archive, not just the
// declared sizes or the size of an individual worksheet.
fn validate_xlsx_archive(bytes: &[u8], mut remaining: u64) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))?;
    ensure!(archive.len() <= 2000, "XLSX com membros excessivos");
    for index in 0..archive.len() {
        let member = archive.by_index(index).context("Membro XLSX inválido")?;
        let declared = member.size();
        let actual = std::io::copy(&mut member.take(remaining + 1), &mut std::io::sink())
            .context("Membro XLSX inválido ou maior que o tamanho declarado")?;
        ensure!(actual <= remaining, "XLSX descompactado excede 128 MiB");
        ensure!(actual == declared, "Tamanho de membro XLSX incorreto");
        remaining -= actual;
    }
    Ok(())
}

pub fn decode(bytes: &[u8], extension: &str) -> Result<Vec<Row>> {
    ensure!(bytes.len() as u64 <= MAX_BYTES, "Inventário excede 32 MiB");
    let rows: Vec<Row> = match extension.to_ascii_lowercase().as_str() {
        "json" => serde_json::from_slice(bytes)?,
        "csv" => parse_csv(bytes)?,
        "xlsx" => {
            use calamine::Reader;
            validate_xlsx_archive(bytes, MAX_XLSX_EXPANDED)?;
            let mut workbook: calamine::Xlsx<_> =
                calamine::open_workbook_from_rs(std::io::Cursor::new(bytes))?;
            let sheet = workbook
                .sheet_names()
                .first()
                .cloned()
                .context("Planilha de inventário ausente")?;
            // Read sparse cells before creating any dense range. A tiny XLSX may
            // contain a cell at the far edge of Excel's coordinate space.
            let mut reader = workbook.worksheet_cells_reader(&sheet)?;
            let mut csv = csv::Writer::from_writer(crate::bounded_io::LimitedWriter::new(
                Vec::new(),
                MAX_BYTES,
            ));
            let mut current = 0;
            let mut values: Vec<String> = Vec::new();
            while let Some(cell) = reader.next_cell()? {
                let (row, column) = cell.get_position();
                ensure!(
                    row as usize <= MAX_ROWS && column < 64,
                    "Planilha de inventário excessiva"
                );
                ensure!(row >= current, "Linhas XLSX fora de ordem");
                while current < row {
                    csv.write_record(&values)?;
                    values.clear();
                    current += 1;
                }
                ensure!(
                    column as usize >= values.len(),
                    "Células XLSX duplicadas ou fora de ordem"
                );
                values.resize(column as usize + 1, String::new());
                values[column as usize] =
                    calamine::Data::from(cell.get_value().clone()).to_string();
            }
            if !values.is_empty() {
                csv.write_record(&values)?;
            }
            parse_csv(&csv.into_inner()?.into_inner())?
        }
        _ => anyhow::bail!("Formato de inventário: use CSV, XLSX ou JSON"),
    };
    ensure!(
        !rows.is_empty() && rows.len() <= MAX_ROWS,
        "Inventário vazio ou excessivo"
    );
    Ok(rows)
}

pub fn write_file(
    path: &Path,
    rows: &[Row],
    expected: Option<crate::session::DiskRevision>,
    pages: &[Page],
    cancel: &AtomicBool,
) -> Result<()> {
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    let bytes = encode_checked(rows, extension, cancel)?;
    cancelled(cancel)?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Inventário excede 32 MiB; exporte uma seleção menor"
    );
    let temporary = crate::preferences::unique_temp_path(path);
    publish_inventory(path, &temporary, &bytes, expected, pages, cancel)
}

fn publish_inventory(
    path: &Path,
    temporary: &Path,
    bytes: &[u8],
    expected: Option<crate::session::DiskRevision>,
    pages: &[Page],
    cancel: &AtomicBool,
) -> Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)?;
    let result = (|| -> Result<()> {
        file.write_all(bytes)?;
        cancelled(cancel)?;
        file.sync_all()?;
        drop(file);
        check_sources(pages, cancel)?;
        let _lock = crate::session::lock_destination(path)?;
        ensure!(
            crate::session::disk_revision(path)? == expected,
            "O inventário de destino mudou. Escolha outro nome para salvar."
        );
        cancelled(cancel)?;
        if expected.is_none() {
            crate::export::publish(temporary, path)?;
            #[cfg(not(windows))]
            let _ = fs::remove_file(temporary);
        } else {
            fs::rename(temporary, path)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

pub fn read_file(path: &Path) -> Result<Vec<Row>> {
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= MAX_BYTES,
        "Inventário excede 32 MiB"
    );
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    decode(
        &bytes,
        path.extension().and_then(|s| s.to_str()).unwrap_or(""),
    )
}

/// A background preparation can finish while the inventory is being read.
/// Return the edited regions and their links, with the snapshot used to validate them.
pub struct Edit {
    pub before: Page,
    pub regions: Vec<crate::model::Region>,
    pub readout_links: Vec<crate::review::ReadoutLink>,
}

impl Edit {
    pub fn still_current(&self, page: &Page) -> bool {
        let old = &self.before;
        old.id == page.id
            && old.source == page.source
            && old.crop == page.crop
            && old.angle == page.angle
            && old.selected == page.selected
            && old.analysis_source_version == page.analysis_source_version
            && old.regions == page.regions
            && old.ocr_reclassifications == page.ocr_reclassifications
            && old.readout_links == page.readout_links
            && !page.needs_ocr()
    }
}

pub fn import_edits(rows: &[Row], mut pages: Vec<Page>, cancel: &AtomicBool) -> Result<Vec<Edit>> {
    let touched: HashSet<_> = rows.iter().map(|row| row.page_id).collect();
    pages.retain(|p| touched.contains(&p.id));
    let updated = apply(rows, &pages, cancel)?;
    Ok(pages
        .into_iter()
        .zip(updated)
        .filter(|(before, after)| {
            before.regions != after.regions || before.readout_links != after.readout_links
        })
        .map(|(before, after)| Edit {
            before,
            regions: after.regions,
            readout_links: after.readout_links,
        })
        .collect())
}

// Match legacy links against the original page, not against rectangles that
// may already belong to someone else after multiple simultaneous edits.
fn sync_readout_links(before: &Page, page: &mut Page) {
    use crate::review::rect_key;
    if page.readout_links.is_empty() {
        return;
    }
    let mut original = HashMap::new();
    let mut changed = HashMap::new();
    for (old, new) in before.regions.iter().zip(&page.regions) {
        original
            .entry((old.kind, rect_key(old.rect)))
            .and_modify(|id| *id = None)
            .or_insert(Some(old.uid));
        if old.rect != new.rect || old.kind != new.kind {
            changed.insert(old.uid, new);
        }
    }
    let resolve = |uid: Option<u64>, rect: Option<BoxN>, kind| {
        let id = match uid {
            Some(id) => id,
            None => original.get(&(kind, rect_key(rect?))).copied().flatten()?,
        };
        changed.get(&id).copied()
    };
    page.readout_links.retain_mut(|link| {
        if let Some(value) = resolve(link.value_uid, Some(link.value), Kind::Value) {
            if value.kind != Kind::Value {
                return false;
            }
            link.value_uid = Some(value.uid);
            link.value = value.rect;
        }
        for (uid, rect, kind) in [
            (&mut link.tag_uid, &mut link.tag, Kind::Tag),
            (&mut link.unit_uid, &mut link.unit, Kind::Unit),
        ] {
            if let Some(region) = resolve(*uid, *rect, kind) {
                *uid = (region.kind == kind).then_some(region.uid);
                *rect = (region.kind == kind).then_some(region.rect);
            }
        }
        true
    });
}

pub fn apply(rows: &[Row], pages: &[Page], cancel: &AtomicBool) -> Result<Vec<Page>> {
    cancelled(cancel)?;
    ensure!(rows.len() <= MAX_ROWS, "Inventário excede 100.000 regiões");
    let mut updated = pages.to_vec();
    let mut regions = HashMap::new();
    for page in pages {
        for (index, region) in page.regions.iter().enumerate() {
            cancelled(cancel)?;
            ensure!(
                regions.insert((page.id, region.uid), index).is_none(),
                "UID de região duplicado"
            );
        }
    }
    for page in &mut updated {
        page.apply_operational_policy();
    }
    let indices: HashMap<_, _> = pages
        .iter()
        .enumerate()
        .map(|(index, page)| (page.id, index))
        .collect();
    ensure!(indices.len() == pages.len(), "ID de página duplicado");
    let mut hashes = HashMap::new();
    let mut seen = HashSet::new();
    for row in rows {
        cancelled(cancel)?;
        ensure!(
            row.schema == 2 && row.region_uid != 0 && seen.insert((row.page_id, row.region_uid)),
            "Inventário antigo, schema inválido ou região duplicada: exporte um novo inventário"
        );
        let index = *indices
            .get(&row.page_id)
            .context("Página do inventário não está selecionada")?;
        let page = &mut updated[index];
        ensure!(
            row.screen == page.label,
            "A página mudou: refaça o OCR e exporte um novo inventário"
        );
        if let std::collections::hash_map::Entry::Vacant(entry) = hashes.entry(page.id) {
            ensure!(!page.needs_ocr(), "Refaça o OCR da página");
            let version = page.source.version()?;
            let image = ingest::load_native(&page.source)?;
            ensure!(
                page.source.version()? == version,
                "A origem mudou durante a importação do inventário"
            );
            entry.insert((image_hash(&image), (image.width(), image.height())));
        }
        ensure!(
            hashes[&page.id].0 == row.source_hash,
            "O inventário pertence a outra revisão da imagem"
        );
        let geometry: ImageGeometry = serde_json::from_str(&row.geometry)?;
        ensure!(
            geometry.valid()
                && geometry.source_size == hashes[&page.id].1
                && geometry.output_size == (row.width, row.height),
            "Geometria inválida no inventário"
        );
        let original = BoxN {
            x: row.source_x,
            y: row.source_y,
            w: row.source_w,
            h: row.source_h,
        };
        ensure!(original.valid(), "Coordenadas de origem inválidas");
        let baseline = geometry
            .map_rect(original)
            .context("Região fora da imagem final")?;
        let normalized = BoxN {
            x: row.x,
            y: row.y,
            w: row.w,
            h: row.h,
        };
        ensure!(
            normalized.valid()
                && row.w_px > 0
                && row.h_px > 0
                && u64::from(row.x_px) + u64::from(row.w_px) <= u64::from(row.width)
                && u64::from(row.y_px) + u64::from(row.h_px) <= u64::from(row.height),
            "Coordenadas finais inválidas"
        );
        let pixel_rect = BoxN {
            x: row.x_px as f32 / row.width as f32,
            y: row.y_px as f32 / row.height as f32,
            w: row.w_px as f32 / row.width as f32,
            h: row.h_px as f32 / row.height as f32,
        };
        let base_px = baseline.to_pixel_rect(row.width, row.height);
        let normalized_changed = [
            normalized.x - baseline.x,
            normalized.y - baseline.y,
            normalized.w - baseline.w,
            normalized.h - baseline.h,
        ]
        .iter()
        .any(|v| v.abs() > 1e-6);
        let pixels_changed = (row.x_px, row.y_px, row.w_px, row.h_px)
            != (
                base_px.0,
                base_px.1,
                base_px.2 - base_px.0,
                base_px.3 - base_px.1,
            );
        if normalized_changed && pixels_changed {
            let px = normalized.to_pixel_rect(row.width, row.height);
            ensure!(
                [
                    px.0.abs_diff(row.x_px),
                    px.1.abs_diff(row.y_px),
                    (px.2 - px.0).abs_diff(row.w_px),
                    (px.3 - px.1).abs_diff(row.h_px)
                ]
                .iter()
                .all(|v| *v <= 1),
                "Coordenadas normalizadas e pixels entram em conflito"
            );
        }
        let rect = if normalized_changed {
            geometry.unmap_edit(original, normalized)
        } else if pixels_changed {
            geometry.unmap_edit(original, pixel_rect)
        } else {
            Some(original)
        }
        .context("Coordenadas fora do recorte exportado")?;
        if normalized_changed || pixels_changed {
            // A point can be valid on both canvases while lying in the letterbox.
            // Round-trip through the actual trim/rotation, allowing one pixel of rounding.
            let edited = if normalized_changed {
                normalized
            } else {
                pixel_rect
            };
            let requested = edited.to_pixel_rect(row.width, row.height);
            let projected = geometry
                .map_rect(rect)
                .context("Coordenadas fora do recorte exportado")?
                .to_pixel_rect(row.width, row.height);
            ensure!(
                rect.clipped_local(page.crop).is_some()
                    && requested.0.abs_diff(projected.0) <= 1
                    && requested.1.abs_diff(projected.1) <= 1
                    && requested.2.abs_diff(projected.2) <= 1
                    && requested.3.abs_diff(projected.3) <= 1,
                "Coordenadas fora do recorte exportado"
            );
        }
        let region_index = *regions
            .get(&(page.id, row.region_uid))
            .context("Região do inventário não existe")?;
        let region = &mut page.regions[region_index];
        ensure!(
            region.rect == original && region.revision() == row.region_revision,
            "A região foi alterada após a exportação do inventário"
        );
        ensure!(
            !matches!(region.kind, Kind::Unit | Kind::Protect | Kind::Tag | Kind::Label | Kind::Interlock)
                || row.kind == region.kind,
            "Unidades e identificadores estáticos não podem ser reclassificados para retirada pelo inventário"
        );
        let changed = region.text != row.text || region.kind != row.kind || region.rect != rect;
        // The legacy remove column reports the operational result. Editing it
        // cannot authorize a static number, dismiss analysis Pending, or turn an
        // automatic Unit into a broad manual protection rectangle.
        if changed {
            ensure!(
                row.kind == Kind::Protect || !row.text.trim().is_empty(),
                "O texto da região não pode ficar vazio."
            );
            ensure!(
                !region.drops_unit_suffix(&row.text),
                "Separe o valor da unidade na revisão antes de corrigir a leitura."
            );
            region.text = row.text.clone();
            region.kind = row.kind;
            region.rect = rect;
            region.manual = true;
            region.independently_confirmed = false;
            region.number_bbox = None;
            region.refresh_numeric_confirmation();
            if !region.confirm_analysis() {
                // An edited status may need independent evidence (e.g. NORMAL).
                // Neither the old reading nor the spreadsheet can authorize it.
                ensure!(
                    region.kind == Kind::Status,
                    "Confira o texto e o tipo da região na revisão."
                );
                region.choose(crate::model::ReviewChoice::Pending);
                region.removal_requested = false;
            }
            page.clear_ocr_reclassification(row.region_uid);
            page.touch_review();
        }
    }
    for (before, page) in pages.iter().zip(&mut updated) {
        cancelled(cancel)?;
        ensure!(
            !hashes.contains_key(&page.id) || !page.needs_ocr(),
            "A origem mudou durante a importação do inventário"
        );
        sync_readout_links(before, page);
        page.apply_operational_policy();
    }
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_inventory_destination_and_late_cancel_preserve_external_bytes() {
        let path = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("inventory-revision.csv"),
        );
        let temp = crate::preferences::unique_temp_path(&path);
        let cancel = AtomicBool::new(false);
        fs::write(&path, b"old").unwrap();
        let old = crate::session::disk_revision(&path).unwrap();
        fs::write(&path, b"new").unwrap();
        for expected in [None, old] {
            assert!(publish_inventory(&path, &temp, b"ours", expected, &[], &cancel).is_err());
            assert!(!temp.exists());
            assert_eq!(fs::read(&path).unwrap(), b"new");
        }
        let now = crate::session::disk_revision(&path).unwrap();
        cancel.store(true, Ordering::Relaxed);
        assert!(publish_inventory(&path, &temp, b"ours", now, &[], &cancel).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(!temp.exists());
        cancel.store(false, Ordering::Relaxed);
        publish_inventory(&path, &temp, b"ours", now, &[], &cancel).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"ours");
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn inventory_collision_preserves_the_unowned_temporary() {
        let target = crate::preferences::unique_temp_path(
            &std::env::temp_dir().join("inventory-collision.csv"),
        );
        let temporary = crate::preferences::unique_temp_path(&target);
        File::create_new(&temporary)
            .unwrap()
            .write_all(b"other")
            .unwrap();
        assert!(publish_inventory(
            &target,
            &temporary,
            b"ours",
            None,
            &[],
            &AtomicBool::new(false)
        )
        .is_err());
        assert_eq!(fs::read(&temporary).unwrap(), b"other");
        assert!(!target.exists());
        fs::remove_file(temporary).unwrap();
    }

    #[test]
    fn repeated_tag_spellings_keep_each_occurrences_value_and_unit_in_all_formats() {
        use crate::model::{Region, Source};
        let path =
            std::env::temp_dir().join(format!("hmi-repeat-inventory-{}.png", std::process::id()));
        image::RgbImage::from_pixel(400, 300, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        let make = |text: &str, kind: Kind, x: f32, y: f32| Region {
            text: text.into(),
            kind,
            rect: BoxN {
                x,
                y,
                w: 0.07,
                h: 0.025,
            },
            manual: true,
            remove: false,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        let mut first = Page::new(0, "first".into(), Source::Image(path.clone()));
        first.analyzed = true;
        first.regions = vec![
            make("PT-100", Kind::Tag, 0.1, 0.3),
            make("12.5", Kind::Value, 0.2, 0.3),
            make("bar", Kind::Unit, 0.3, 0.3),
            make("PT_100", Kind::Tag, 0.55, 0.6),
            make("23.0", Kind::Value, 0.65, 0.6),
            make("psi", Kind::Unit, 0.75, 0.6),
        ];
        let mut second = Page::new(1, "second".into(), Source::Image(path.clone()));
        second.analyzed = true;
        second.regions = vec![
            make("PT-100", Kind::Tag, 0.1, 0.3),
            make("7.2", Kind::Value, 0.2, 0.3),
            make("kg", Kind::Unit, 0.3, 0.3),
        ];
        let mut settings = Settings::default();
        settings.apply_preset_original();
        let rows = collect(
            &[first, second],
            &settings,
            &AtomicBool::new(false),
            |_, _, _| {},
        )
        .unwrap();
        for format in ["csv", "xlsx", "json"] {
            let decoded = decode(&encode(&rows, format).unwrap(), format).unwrap();
            for (page, region, value, unit) in [
                (0, 0, "12.5", "bar"),
                (0, 3, "23.0", "psi"),
                (1, 0, "7.2", "kg"),
            ] {
                let row = decoded
                    .iter()
                    .find(|r| r.page_id == page && r.region_id == region)
                    .unwrap();
                assert_eq!(
                    (&*row.value, &*row.unit),
                    (value, unit),
                    "{format}: {page}/{region}"
                );
            }
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn import_preserves_source_geometry_and_numeric_bounds_and_rejects_partial_updates() {
        use crate::model::{OutputResolution, Region, Source};
        let directory = std::env::temp_dir().join(format!(
            "hmi-inventory-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("source.png");
        image::RgbImage::from_pixel(128, 96, image::Rgb([192u8; 3]))
            .save(&path)
            .unwrap();
        let mut page = Page::new(0, "Separação de gás".into(), Source::Image(path));
        page.crop = BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.8,
            h: 0.8,
        };
        page.angle = 1.5;
        page.analyzed = true;
        let rect = BoxN {
            x: 0.3,
            y: 0.3,
            w: 0.2,
            h: 0.1,
        };
        let number = BoxN { w: 0.15, ..rect };
        page.regions.push(Region {
            manual: true,
            remove: true,
            numeric_only: true,
            number_bbox: Some(number),
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28.5".into(),
            rect,
            kind: Kind::Value,
        });
        page.readout_links.push(crate::review::ReadoutLink {
            role: crate::review::ReadoutRole::Pv,
            value_uid: Some(page.regions[0].uid),
            value: rect,
            tag_uid: None,
            unit_uid: None,
            tag: None,
            unit: None,
        });
        let mut settings = Settings {
            resolution: OutputResolution::FullHd1920x1080,
            ..Settings::default()
        };
        settings.trim_system_chrome = false;
        let cancel = AtomicBool::new(false);
        let rows = collect(
            std::slice::from_ref(&page),
            &settings,
            &cancel,
            |_, _, _| {},
        )
        .unwrap();
        for extension in ["csv", "xlsx", "json"] {
            let encoded = encode(&rows, extension).unwrap();
            let decoded = decode(&encoded, extension).unwrap();
            let imported = apply(&decoded, std::slice::from_ref(&page), &cancel).unwrap();
            assert_eq!(
                imported[0].regions[0].rect, rect,
                "Round trip through {extension} must not accumulate deskew"
            );
            assert_eq!(imported[0].regions[0].number_bbox, Some(number));
            assert!(imported[0].regions[0].authorized_for_removal());
        }
        let mut shifted = rows.clone();
        shifted[0].x_px += 20;
        let imported = import_edits(&shifted, vec![page.clone()], &cancel).unwrap();
        assert_eq!(
            imported[0].readout_links[0].value,
            imported[0].regions[0].rect
        );
        assert!(
            imported[0].regions[0].rect.x + imported[0].regions[0].rect.w * 0.5
                > rect.x + rect.w * 0.5
        );
        let mut reclassified = rows.clone();
        reclassified[0].kind = Kind::Status;
        for text in ["NORMAL", "  Normal  "] {
            reclassified[0].text = text.into();
            let edits = import_edits(&reclassified, vec![page.clone()], &cancel).unwrap();
            assert!(edits[0].readout_links.is_empty());
            let status = &edits[0].regions[0];
            assert_eq!(status.kind, Kind::Status);
            assert_eq!(
                status.review_choice,
                Some(crate::model::ReviewChoice::Pending)
            );
            assert!(!status.remove && !status.removal_requested && !status.independently_confirmed);
            assert!(!status.numeric_only && status.number_bbox.is_none());
            let mut revised = page.clone();
            revised.regions = edits[0].regions.clone();
            assert!(!edits[0].still_current(&revised));
            assert!(apply(&rows, &[revised], &cancel).is_err());
        }
        let mut invalid = rows.clone();
        invalid[0].text = "99".into();
        invalid.push(rows[0].clone());
        assert!(apply(&invalid, std::slice::from_ref(&page), &cancel).is_err());
        assert_eq!(
            page.regions[0].text, "28.5",
            "A rejected import must not apply earlier rows"
        );
        invalid = rows;
        invalid[0].source_hash = "0".repeat(64);
        assert!(apply(&invalid, &[page], &cancel).is_err());
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn formats_round_trip_unicode_quotes_commas_newlines_and_final_coordinates() {
        let geometry = ImageGeometry::new((1000, 800), (100, 80, 800, 600), 2., (3072, 1806));
        let source = BoxN {
            x: 0.3,
            y: 0.3,
            w: 0.2,
            h: 0.1,
        };
        let rect = geometry.map_rect(source).unwrap();
        let (x, y, x1, y1) = rect.to_pixel_rect(3072, 1806);
        let row = Row {
            schema: 1,
            region_uid: 1,
            region_revision: String::new(),
            page_id: 0,
            region_id: 0,
            screen: "Separação, \"gás\"\nPT-BR".into(),
            kind: Kind::Tag,
            text: "PT-201A".into(),
            unit: "°C".into(),
            value: "14,85".into(),
            remove: false,
            policy_action: "preserved".into(),
            requested_remove: None,
            effective_kind: None,
            pixel_result: String::new(),
            ocr_reclassified_from: None,
            width: 3072,
            height: 1806,
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            x_px: x,
            y_px: y,
            w_px: x1 - x,
            h_px: y1 - y,
            source_x: source.x,
            source_y: source.y,
            source_w: source.w,
            source_h: source.h,
            source_hash: "0".repeat(64),
            geometry: serde_json::to_string(&geometry).unwrap(),
        };
        for extension in ["csv", "xlsx", "json"] {
            let encoded = encode(std::slice::from_ref(&row), extension).unwrap();
            let decoded = decode(&encoded, extension).unwrap();
            assert_eq!(decoded[0].screen, row.screen);
            assert_eq!(decoded[0].unit, "°C");
            assert_eq!(decoded[0].x_px, row.x_px);
            assert!((decoded[0].x - row.x).abs() < 1e-6);
        }
        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend(encode(&[row], "csv").unwrap());
        assert_eq!(decode(&bom, "csv").unwrap().len(), 1);
    }
}

#[cfg(test)]
mod regression {
    use super::*;
    use crate::model::{Region, Source};
    fn fixture(name: &str, kind: Kind, text: &str) -> (std::path::PathBuf, Page) {
        let path = std::env::temp_dir().join(format!(
            "hmi-inventory-regression-{}-{name}.bmp",
            std::process::id()
        ));
        image::RgbImage::from_pixel(100, 100, image::Rgb([192; 3]))
            .save(&path)
            .unwrap();
        let mut page = Page::new(0, name.into(), Source::Image(path.clone()));
        page.analyzed = true;
        page.regions.push(Region {
            text: text.into(),
            kind,
            rect: BoxN {
                x: 0.2,
                y: 0.2,
                w: 0.2,
                h: 0.1,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        (path, page)
    }
    #[test]
    fn source_revision_is_bound_before_progress_and_checked_before_publication() {
        let (path, page) = fixture("changed", Kind::Tag, "PT-100");
        let cancel = AtomicBool::new(false);
        let pages = [page];
        let changed = collect(&pages, &Settings::default(), &cancel, |_, _, _| {
            image::RgbImage::from_pixel(108, 100, image::Rgb([130u8; 3]))
                .save(&path)
                .unwrap();
        });
        assert!(changed.is_err());
        let dst = path.with_extension("json");
        let temp = crate::preferences::unique_temp_path(&dst);
        assert!(publish_inventory(&dst, &temp, b"stale", None, &pages, &cancel).is_err());
        assert!(!dst.exists() && !temp.exists());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn reject_empty_identifiers_lost_suffix_and_letterbox_position() {
        let (path, mut page) = fixture("letterbox", Kind::Tag, "PT-100");
        page.crop = BoxN {
            x: 0.25,
            y: 0.,
            w: 0.5,
            h: 1.,
        };
        page.regions[0].rect = BoxN {
            x: 0.30,
            y: 0.30,
            w: 0.05,
            h: 0.06,
        };
        let cancel = AtomicBool::new(false);
        let pages = [page];
        let rows = collect(&pages, &Settings::default(), &cancel, |_, _, _| {}).unwrap();
        let mut moved = rows.clone();
        moved[0].x_px = 900;
        assert!(apply(&moved, &pages, &cancel).is_err());
        moved[0].x_px = 1300;
        assert!(apply(&moved, &pages, &cancel).is_ok());
        for (kind, text, edited) in [
            (Kind::Tag, "PT-100", "  "),
            (Kind::Unit, "barg", ""),
            (Kind::Value, "12 barg", "12"),
        ] {
            let mut input = pages.clone();
            let region = &mut input[0].regions[0];
            region.kind = kind;
            region.text = text.into();
            let mut edited_rows = rows.clone();
            edited_rows[0].kind = kind;
            edited_rows[0].region_revision = region.revision();
            edited_rows[0].text = edited.into();
            assert!(apply(&edited_rows, &input, &cancel).is_err());
            assert_eq!(input[0].regions[0].text, text);
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn unchanged_inventory_does_not_turn_automatic_tags_into_manual_overrides() {
        let (path, page) = fixture("unchanged", Kind::Tag, "PT-100");
        let cancel = AtomicBool::new(false);
        let rows = collect(
            std::slice::from_ref(&page),
            &Settings::default(),
            &cancel,
            |_, _, _| {},
        )
        .unwrap();
        let mut updated = apply(&rows, std::slice::from_ref(&page), &cancel)
            .unwrap()
            .remove(0);
        assert!(!updated.regions[0].manual);
        assert!(updated.regions[0].independently_confirmed);
        let mut detected = updated.regions[0].clone();
        detected.text = "PT-200".into();
        updated.replace_ocr_regions(vec![detected]);
        assert_eq!(updated.regions[0].text, "PT-200");
        let mut edited = rows;
        edited[0].text = "PT-300".into();
        let changed = apply(&edited, &[page], &cancel).unwrap();
        assert!(changed[0].regions[0].manual);
        assert_eq!(changed[0].regions[0].text, "PT-300");
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn unit_policy_in_the_inventory_matches_the_renderer() {
        let (path, page) = fixture("unit", Kind::Unit, "bar");
        let cancel = AtomicBool::new(false);
        let mut settings = Settings::default();
        settings.apply_preset_original();
        for remove in [false, true] {
            settings.remove_units = remove;
            let rows = collect(
                std::slice::from_ref(&page),
                &settings,
                &cancel,
                |_, _, _| {},
            )
            .unwrap();
            assert_eq!(rows[0].policy_action, "preserved");
            assert!(!rows[0].remove);
            assert_eq!(
                crate::processing::removal_action(&page.regions[0], &page, &settings),
                rows[0].policy_action
            );
            let mut legacy_import = rows;
            legacy_import[0].remove = true;
            let updated = apply(&legacy_import, std::slice::from_ref(&page), &cancel).unwrap();
            assert_eq!(updated[0].regions[0].uid, page.regions[0].uid);
            assert!(!updated[0].regions[0].remove);
            assert!(!updated[0].regions[0].manual);
            assert_eq!(
                updated[0].regions[0].review_choice,
                Some(crate::model::ReviewChoice::Keep)
            );
        }
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn legacy_inventory_remove_flags_cannot_authorize_static_numbers_or_clear_analysis_pending() {
        let (path, mut page) = fixture("legacy-remove", Kind::Value, "25");
        page.regions[0].numeric_only = true;
        page.regions[0].number_bbox = Some(page.regions[0].rect);
        let cancel = AtomicBool::new(false);
        for pending in [false, true] {
            if pending {
                page.regions[0].choose(crate::model::ReviewChoice::Remove);
                page.regions[0].choose(crate::model::ReviewChoice::Pending);
            }
            let mut rows = collect(
                std::slice::from_ref(&page),
                &Settings::default(),
                &cancel,
                |_, _, _| {},
            )
            .unwrap();
            rows[0].remove = true;
            let updated = apply(&rows, std::slice::from_ref(&page), &cancel).unwrap();
            let region = &updated[0].regions[0];
            assert_eq!(region.uid, page.regions[0].uid);
            assert!(!region.remove);
            if pending {
                assert_eq!(
                    region.review_choice,
                    Some(crate::model::ReviewChoice::Pending)
                );
                assert!(crate::review::issue(&updated[0], 0).is_some());
                rows[0].text = "26".into();
                let corrected = apply(&rows, std::slice::from_ref(&page), &cancel).unwrap();
                assert_eq!(corrected[0].regions[0].uid, region.uid);
                assert!(corrected[0].regions[0].authorized_for_removal());
                assert!(crate::review::issue(&corrected[0], 0).is_none());
            } else {
                assert!(!region.manual);
                assert_eq!(region.review_choice, None);
            }
        }
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn xlsx_expansion_budget_counts_streamed_bytes_across_all_members() {
        use std::io::Cursor;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for member in ["first.xml", "second.xml"] {
            zip.start_file(member, options).unwrap();
            zip.write_all(&[b' '; 32 * 1024]).unwrap();
        }
        let mut bytes = zip.finish().unwrap().into_inner();
        assert!(bytes.len() < 1024);
        validate_xlsx_archive(&bytes, 64 * 1024).unwrap();
        for budget in [32 * 1024 - 1, 64 * 1024 - 1] {
            let err = validate_xlsx_archive(&bytes, budget).unwrap_err();
            assert!(err.to_string().contains("XLSX descompactado excede"));
        }

        // Corrupt both length fields equally so a comparison of ZIP headers
        // alone cannot detect the mismatch. The stream check must run first.
        let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[22..26].copy_from_slice(&1u32.to_le_bytes());
        bytes[central + 24..central + 28].copy_from_slice(&1u32.to_le_bytes());
        let err = decode(&bytes, "xlsx").unwrap_err();
        assert!(err.to_string().contains("Membro XLSX inválido"));
    }

    #[test]
    fn sparse_xlsx_coordinates_are_rejected_before_dense_materialization() {
        let mut workbook = rust_xlsxwriter::Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.write_string(0, 0, "schema").unwrap();
        sheet.write_string(1_000_000, 16_000, "1").unwrap();
        let bytes = workbook.save_to_buffer().unwrap();
        assert!(bytes.len() < 10_000);
        let error = decode(&bytes, "xlsx").unwrap_err();
        assert!(error
            .to_string()
            .contains("Planilha de inventário excessiva"));
    }
}

#[cfg(test)]
mod selective_integration_tests {
    use super::*;
    fn row() -> Row {
        serde_json::from_value(serde_json::json!({
            "schema":2,"page_id":9007199254740993_u64,"region_id":0,"region_uid":18446744073709551614_u64,
            "region_revision":"test","screen":"=literal","kind":"Label","text":"literal","unit":"","value":"",
            "remove":false,"policy_action":"preserve","width":100,"height":100,
            "x":0.1,"y":0.1,"w":0.1,"h":0.1,"x_px":10,"y_px":10,"w_px":10,"h_px":10,
            "source_x":0.1,"source_y":0.1,"source_w":0.1,"source_h":0.1,"source_hash":"hash","geometry":"{}"
        })).unwrap()
    }
    #[test]
    fn xlsx_preserves_large_page_and_region_ids_and_rejects_oversized_cells() {
        let input = row();
        let bytes = encode(std::slice::from_ref(&input), "xlsx").unwrap();
        let result = decode(&bytes, "xlsx").unwrap();
        assert_eq!(result[0].page_id, input.page_id);
        assert_eq!(result[0].region_uid, input.region_uid);
        assert_eq!(result[0].screen, "=literal");
        let mut too_wide = input;
        too_wide.text = "😀".repeat(16384);
        assert!(encode(&[too_wide], "xlsx").is_err());
    }
}
