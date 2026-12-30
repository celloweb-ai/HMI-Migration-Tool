//! A motor symbol can contain the same M as a mode on a faceplate.
//! Check the drawing independently of the word recognizer. A positive result
//! only preserves an existing label. It never authorizes pixel removal.
use super::*;

/// A free-standing label just above a dotted signal line is part of the
/// drawing. A mode inside a readout, colored tile or frame must not qualify.
pub(super) fn signal_label(rgb: &RgbImage, rect: BoxN) -> bool {
    let (w, h) = rgb.dimensions();
    let (l, t, r, b) = rect.to_pixel_rect(w, h);
    let g = b.saturating_sub(t);
    if !(16..=100).contains(&g)
        || !(g / 2..=g * 3 / 2).contains(&r.saturating_sub(l))
        || l < g
        || t < g / 4
        || r + 2 * g >= w
        || b + g / 2 >= h
    {
        return false;
    }
    let level = |x, y| {
        let p = rgb.get_pixel(x, y).0;
        (crate::pixel_ops::px_sat(p) <= 12).then(|| crate::pixel_ops::luma(p))
    };
    let Some(bg @ 160..=207) = level(l - g / 4, t) else {
        return false;
    };
    let bare = |x, y| level(x, y).is_some_and(|v| v.abs_diff(bg) <= 5);
    if !(l - g / 4..r + g / 4).all(|x| bare(x, t - g / 6) && bare(x, b))
        || !(t - g / 6..b).all(|y| bare(l - g / 4, y) && bare(r + g / 4, y))
        || !(t..b).any(|y| (l..r).any(|x| level(x, y).is_some_and(|v| v < 65)))
    {
        return false;
    }
    // Require at least six separate, regularly spaced dots extending
    // beyond both sides of the label. Test two scanlines per dot.
    let dot = |x, y| level(x, y).is_some_and(|v| (30..=96).contains(&bg.saturating_sub(v)));
    (b + 1..=b + g / 3).any(|y| {
        let mut starts = Vec::new();
        let mut x = l - g;
        while x < r + 2 * g {
            if !dot(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < r + 2 * g && dot(x, y) {
                x += 1;
            }
            if start == l - g || x == r + 2 * g {
                continue;
            }
            if !(g / 10..=g / 3).contains(&(x - start))
                || !dot((start + x) / 2, y + (g / 12).max(1))
            {
                return false;
            }
            starts.push(start);
        }
        if starts.len() < 6 || starts[0] >= l || starts[starts.len() - 1] <= r {
            return false;
        }
        let pitch = starts[1] - starts[0];
        (g / 3..=g).contains(&pitch)
            && starts
                .windows(2)
                .all(|pair| (pair[1] - pair[0]).abs_diff(pitch) <= 2)
    })
}

pub(super) fn wired_motor(rgb: &RgbImage, rect: BoxN) -> bool {
    if !rect.valid() {
        return false;
    }
    let (left, top, right, bottom) = rect.to_pixel_rect(rgb.width(), rgb.height());
    let g = (bottom - top) as i32;
    if !(12..=128).contains(&g) || !(0.45..=1.55).contains(&((right - left) as f32 / g as f32)) {
        return false;
    }
    let cx = ((left + right) / 2) as i32;
    let cy = ((top + bottom) / 2) as i32;
    let pixel = |x: i32, y: i32| rgb.get_pixel_checked(x as u32, y as u32).map(|p| p.0);
    let dark = |x, y| {
        pixel(x, y)
            .is_some_and(|p| crate::pixel_ops::px_sat(p) <= 24 && crate::pixel_ops::luma(p) < 85)
    };
    // Sample outside the letter, on both sides of each possible connection.
    // Opposite rims must be parallel or lie on one ellipse.
    let band = (g / 16).clamp(1, 4);
    let rim = |dx: i32, dy: i32| {
        // Do not let a vertical leg of M become the enclosure when the
        // detected box falls between source pixels.
        (g / 2 + band..=g * 3 / 2)
            .find(|d| {
                [-5, -4, -3, 3, 4, 5].into_iter().all(|n| {
                    let t = n * g / 20;
                    (-band..=band)
                        .any(|k| dark(cx + dx * (d + k) - dy * t, cy + dy * (d + k) + dx * t))
                })
            })
            .map(|d| d + band + 1)
    };
    let (Some(l), Some(r), Some(t), Some(b)) = (rim(-1, 0), rim(1, 0), rim(0, -1), rim(0, 1))
    else {
        return false;
    };
    let (rx, ry) = ((r + l) / 2, (t + b) / 2);
    let (x, y) = (cx + (r - l) / 2, cy + (b - t) / 2);
    if (l - r).abs() > g / 2 || (t - b).abs() > g / 2 || rx.min(ry) * 4 < rx.max(ry) * 3 {
        return false;
    }
    let point = |dx: i32, dy: i32, u: i32, v: i32| (x + dx * u - dy * v, y + dy * u + dx * v);
    let axes = [
        (1, 0, rx, ry),
        (-1, 0, rx, ry),
        (0, 1, ry, rx),
        (0, -1, ry, rx),
    ];
    // A centered external wire distinguishes the enclosure from a keycap.
    let connected = axes.iter().any(|&(dx, dy, a, _)| {
        (-g / 3..=g / 3).any(|off| {
            let len = (g / 4).max(4);
            (0..len)
                .filter(|i| {
                    let (u, v) = point(dx, dy, a + band + 2 + i, off);
                    pixel(u, v).is_some_and(|p| {
                        crate::pixel_ops::px_sat(p) <= 18 && crate::pixel_ops::luma(p) <= 117
                    })
                })
                .count() as i32
                * 4
                >= len * 3
        })
    });
    if !connected {
        return false;
    }
    let square = axes.iter().all(|&(dx, dy, a, b)| {
        (-b..=b)
            .filter(|&i| {
                (-band - 1..=band + 1).any(|k| {
                    let (u, v) = point(dx, dy, a + k, i);
                    dark(u, v)
                })
            })
            .count() as i32
            * 10
            >= (2 * b + 1) * 9
    });
    // Round frames curve away from the sampled chords. Allow a narrow band
    // for antialiasing but require continuous evidence in every quadrant.
    let circle = !square
        && (0..4).all(|quad| {
            (0..12)
                .filter(|i| {
                    let angle = (quad * 12 + i) as f32 * std::f32::consts::TAU / 48.;
                    let (sin, cos) = angle.sin_cos();
                    (-band - 1..=band + g / 10).any(|k| {
                        let (u, v) = (
                            x + ((rx + k) as f32 * cos).round() as i32,
                            y + ((ry + k) as f32 * sin).round() as i32,
                        );
                        // Rasterized circles have staircase corners. Allow one pixel
                        // along the tangent without accepting a missing arc.
                        dark(u, v)
                            || dark(u + 1, v)
                            || dark(u - 1, v)
                            || dark(u, v + 1)
                            || dark(u, v - 1)
                    })
                })
                .count()
                >= 11
        });
    if !square && !circle {
        return false;
    }
    // Reject filled mode cells, bright value fields and red command badges.
    let mut neutral = 0;
    for i in 0..24 {
        let angle = i as f32 * std::f32::consts::TAU / 24.;
        let (sin, cos) = angle.sin_cos();
        let scale = if square {
            0.78 / sin.abs().max(cos.abs())
        } else {
            0.78
        };
        let p = pixel(
            x + (rx as f32 * cos * scale).round() as i32,
            y + (ry as f32 * sin * scale).round() as i32,
        );
        if p.is_some_and(|p| {
            crate::pixel_ops::px_sat(p) <= 18 && (158..=218).contains(&crate::pixel_ops::luma(p))
        }) {
            neutral += 1;
        }
    }
    neutral >= 18
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    #[test]
    #[ignore = "Requires a private source crop and its previous review session"]
    fn native_signal_label() {
        let dir = std::path::PathBuf::from(std::env::var_os("HMI_SIGNAL_CASE").unwrap());
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json")).unwrap()).unwrap();
        let crop: BoxN = serde_json::from_value(data["source_crop"].clone()).unwrap();
        let regions: Vec<crate::model::Region> =
            serde_json::from_value(data["regions"].clone()).unwrap();
        let img = image::open(dir.join("original-crop.png"))
            .unwrap()
            .into_rgb8();
        let mut checked = 0;
        for r in regions.iter().filter(|r| r.text == "M") {
            assert_eq!(
                signal_label(&img, r.rect.local(crop)),
                r.review_choice == Some(crate::model::ReviewChoice::Pending)
            );
            checked += 1;
        }
        assert!(checked >= 2);
    }

    #[test]
    fn signal_label_requires_a_bare_letter_and_regular_dots() {
        let mut img = RgbImage::from_pixel(320, 160, Rgb([192; 3]));
        let rect = BoxN {
            x: 0.375,
            y: 0.25,
            w: 0.125,
            h: 0.25,
        };
        for y in 45..76 {
            for x in 126..131 {
                img.put_pixel(x, y, Rgb([10; 3]));
            }
        }
        assert!(!signal_label(&img, rect));
        for x in (65..260).step_by(20) {
            for i in x..x + 7 {
                for y in 84..91 {
                    img.put_pixel(i, y, Rgb([128; 3]));
                }
            }
        }
        assert!(signal_label(&img, rect));
        let mut framed = img.clone();
        for x in 110..171 {
            framed.put_pixel(x, 80, Rgb([76; 3]));
        }
        assert!(!signal_label(&framed, rect));
        for x in 70..260 {
            for y in 84..91 {
                img.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        assert!(!signal_label(&img, rect));
    }
    fn symbol(circle: bool, wire: bool, fill: u8) -> RgbImage {
        RgbImage::from_fn(160, 160, |x, y| {
            let dx = x.abs_diff(80);
            let dy = y.abs_diff(80);
            let radius = if circle {
                ((dx * dx + dy * dy) as f32).sqrt().round() as u32
            } else {
                dx.max(dy)
            };
            if (32..=34).contains(&radius) || (wire && dx < 2 && y < 47) {
                Rgb([20; 3])
            } else if radius < 32 {
                Rgb([fill; 3])
            } else {
                Rgb([192; 3])
            }
        })
    }
    #[test]
    fn closed_wired_enclosure_is_distinct_from_a_field_key_or_open_outline() {
        let m = BoxN {
            x: 0.40,
            y: 0.375,
            w: 0.20,
            h: 0.25,
        };
        for circle in [true, false] {
            assert!(wired_motor(&symbol(circle, true, 192), m));
            assert!(!wired_motor(&symbol(circle, false, 192), m));
            assert!(!wired_motor(&symbol(circle, true, 221), m));
            assert!(!wired_motor(&symbol(circle, true, 110), m));
            let mut open = symbol(circle, true, 192);
            for y in 57..104 {
                for x in 95..125 {
                    open.put_pixel(x, y, Rgb([192; 3]));
                }
            }
            assert!(!wired_motor(&open, m));
        }
        assert!(!wired_motor(
            &symbol(false, true, 192),
            BoxN { x: 0., y: 0., ..m }
        ));
    }
}
