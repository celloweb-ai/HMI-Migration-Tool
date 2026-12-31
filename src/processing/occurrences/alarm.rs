//! Individual evidence for both printed and active alarm limits. A protection
//! mask or an OCR decision is not proof that both letters survived rendering.
use super::*;
use crate::experion_theme::OccurrenceEvidence;

pub(super) fn is_limit(r: &Region) -> bool {
    matches!(r.kind, Kind::Alarm | Kind::ActiveAlarm)
        && crate::model::seals::preserved_alarm_limit(r)
}

#[derive(Default)]
struct Strokes {
    count: usize,
    kept: usize,
    erased: usize,
}

impl Strokes {
    fn record(&mut self, output: u8) {
        self.count += 1;
        self.kept += usize::from(output < 145);
        self.erased += usize::from(output >= 170);
    }
}

pub(super) fn measure(
    before: &RgbImage,
    after: &RgbImage,
    rect: BoxN,
    region: &Region,
) -> (OccurrenceResult, Option<OccurrenceEvidence>) {
    use OccurrenceResult::*;
    let (w, h) = before.dimensions();
    let [x, y, r, b] = [
        rect.x * w as f32,
        rect.y * h as f32,
        (rect.x + rect.w) * w as f32,
        (rect.y + rect.h) * h as f32,
    ]
    .map(|v| v.round() as u32);
    if before.dimensions() != after.dimensions()
        || r > w
        || b > h
        || x >= r
        || y >= b
        || u64::from(r - x) * u64::from(b - y) > 16384
    {
        return (Inconclusive, None);
    }
    let (width, height) = (r - x, b - y);
    let n = (width * height) as usize;
    let (mut low, mut high, mut equal) = (u8::MAX, 0, 0);
    let (mut dark, mut bright) = (Strokes::default(), Strokes::default());
    let (mut field, mut area, mut cleared) = (0, 0, 0);
    for j in y..b {
        for i in x..r {
            let a = luma(before.get_pixel(i, j).0);
            let z = after.get_pixel(i, j)[0];
            low = low.min(a);
            high = high.max(a);
            equal += usize::from(a == z);
            if a < 128 {
                dark.record(z);
            }
            // Reverse-video cells have a dark field and bright strokes.
            // Ignore the halo and the neighbouring surface around the tile.
            if (x + width / 6..r - width / 8).contains(&i)
                && (y + height / 6..b - height / 6).contains(&j)
            {
                area += 1;
                if a < 160 {
                    field += 1;
                    cleared += usize::from(z >= 170);
                }
                if a >= 180 {
                    bright.record(z);
                }
            }
        }
    }
    if high - low < 32 || n < 6 {
        return (Inconclusive, None);
    }
    let proof = |result, method, samples, matched| {
        (
            result,
            Some(OccurrenceEvidence {
                method,
                samples,
                matched,
            }),
        )
    };
    if equal == n {
        if dark.count < 8 && !(region.manual || region.independently_confirmed) {
            return proof(UnchangedFragment, "identical_alarm_fragment", n, n);
        }
        return proof(Preserved, "alarm_luminance", n, n);
    }
    // Detect polarity from the source alone. An erased white letter on a
    // still-dark field must not be mistaken for an intact dark stroke.
    let inverse = field * 5 >= area * 3 && bright.count >= 8;
    let (ink, method) = if inverse && cleared * 2 < field {
        std::mem::swap(&mut bright.kept, &mut bright.erased);
        (bright, "alarm_bright_strokes")
    } else if inverse {
        (bright, "alarm_inverted_strokes")
    } else {
        (dark, "alarm_strokes")
    };
    let result = if ink.count < 8 {
        Inconclusive
    } else if ink.kept == ink.count {
        Preserved
    } else if ink.erased >= 4 && ink.erased * 20 >= ink.count {
        LostAlarm
    } else {
        Inconclusive
    };
    proof(result, method, ink.count, ink.kept)
}
