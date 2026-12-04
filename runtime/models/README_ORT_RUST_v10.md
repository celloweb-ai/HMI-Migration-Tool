# UARU HMI Cropped-Canvas Semantic Segmentation (`uaru_hmi_canvas_seg_v10.onnx`)

Modelo ONNX (Opset 13, 101,3 KB) treinado exclusivamente sobre a área útil Silver (`#C0C0C0`) das telas do projeto **MODEC / Honeywell UARU FPSO** (`4103-50-6200-G18-0007-001 Rev AB1` + `4103-50-6200-J25-0002-001 Rev AB`), alcançando **98,00% de acurácia por pixel** em 6 páginas inéditas (`1.011 ms` por tela inteira em CPU; compatível com DirectML em GPU integrada).

## Contrato de Tensores (`ort`)
- **Input**: `input` — `float32`, shape `[batch, 3, height, width]` (dinâmico), ordem **RGB**, normalizado em `[0.0, 1.0]` (`pixel_u8 as f32 / 255.0`).
- **Output**: `probs` — `float32`, shape `[batch, 7, height, width]`, probabilidades pós-Softmax nas 7 classes:
  - `0`: `background_canvas` (`#C0C0C0` — manter)
  - `1`: `static_pipe_equip` (tubulações, vasos e contornos estáticos — preservar)
  - `2`: `static_text_label` (tagnames `#808080`, unidades e rótulos — preservar / OCR)
  - `3`: `dynamic_value_box` (caixas PV/SP/OP, totalizadores, timers — limpar/inpaint para `#C0C0C0`)
  - `4`: `dynamic_mode_badge` (badges `M`, `L`, `MOS`, `ASUO`, `PSD`, `PST`, `SBY`, `DTY` — neutralizar)
  - `5`: `alarm_indicator` (alarmes `#EE3124`, `#FFC627`, `#00BFBF`, `#FF00FF` — remover)
  - `6`: `process_symbol` (válvulas, bombas, motores, detectores FGS/SIS — detectar/vetorizar)

## Pré-recorte determinístico `#C0C0C0` + Inferência em Rust (`ort` 2.x + `image`)
```rust
use image::{RgbImage, imageops};
use ort::{session::Session, value::Tensor};

/// Recorta a área útil Experion PKS (Silver #C0C0C0 ±6) removendo margens PDF e barra superior (~85 px @ 150 DPI).
pub fn crop_experion_canvas(img: &RgbImage, top_bar_px: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    for (x, y, p) in img.enumerate_pixels() {
        let [r, g, b] = p.0;
        if r.abs_diff(192) <= 6 && g.abs_diff(192) <= 6 && b.abs_diff(192) <= 6 {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    let x0 = (min_x + 2).min(w.saturating_sub(1));
    let y0 = (min_y + top_bar_px).min(h.saturating_sub(1));
    let cw = max_x.saturating_sub(x0 + 2).max(1);
    let ch = max_y.saturating_sub(y0 + 2).max(1);
    imageops::crop_imm(img, x0, y0, cw, ch).to_image()
}

// Carregando no `ort` (CPU ou DirectML para GPU integrada no Windows):
// let mut session = Session::builder()?
//     .with_execution_providers([ort::execution_providers::DirectMLExecutionProvider::default().build()])?
//     .commit_from_file("uaru_hmi_canvas_seg_v10.onnx")?;
// let outputs = session.run(ort::inputs!["input" => Tensor::from_array(input_nchw)?])?;
// let probs = outputs["probs"].try_extract_array::<f32>()?; // [1, 7, H, W]
```
