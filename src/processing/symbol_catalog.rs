//! Static symbol geometry v1. Reference: PID2HMI 0.16.1, Experion shapes.
//! Dimensions measured on the actual drawing, not the fractional ports in
//! its manifest. Never stamp a template, tag or alarm state onto a raster.

/// Coordinates are in the local reference drawing. The opposed bases meet
/// the pipe on the *same* axis as their common vertex, at every scale.
#[derive(Clone, Copy)]
pub(super) struct Valve {
    pub view: (u32, u32),
    pub axis: u32,
    pub inset: u32,
    pub half_height: u32,
}

// (width, height), centreline, base inset, half-height of the triangles.
const MANUAL: Valve = Valve {
    view: (80, 48),
    axis: 24,
    inset: 8,
    half_height: 16,
};
const BALL: Valve = Valve {
    view: (88, 52),
    axis: 26,
    inset: 12,
    half_height: 16,
};
const CONTROL: Valve = Valve {
    view: (88, 96),
    axis: 70,
    inset: 10,
    half_height: 18,
};
const THREE_WAY: Valve = Valve {
    view: (88, 104),
    axis: 62,
    inset: 10,
    half_height: 16,
};

impl Valve {
    // A prefix only proposes a body. In particular HV and FCV are ambiguous.
    // The caller still has to prove both triangles and the connection axis.
    pub fn candidate(tag: &str) -> Option<Self> {
        match tag.split_once('-')?.0 {
            "BV" => Some(BALL),
            "HV" | "KGV" => Some(MANUAL),
            "V3W" => Some(THREE_WAY),
            _ if crate::model::is_valve_tag(tag) => Some(CONTROL),
            _ => None,
        }
    }

    pub fn ports(self, turns: u8) -> [(u32, u32); 2] {
        let (w, h) = self.view;
        [self.inset, w - self.inset].map(|x| match turns % 4 {
            0 => (x, self.axis),
            1 => (h - self.axis, x),
            2 => (w - x, h - self.axis),
            _ => (self.axis, w - x),
        })
    }

    /// The interior mask omits contour thickness and often the centre hub.
    /// Allow PDF anisotropy but reject long lines and detached thin wedges.
    pub fn matches_body(self, span: usize, height: usize) -> bool {
        let [start, end] = self.ports(0);
        let observed = span * (2 * self.half_height) as usize;
        let reference = height * (end.0 - start.0) as usize;
        observed * 2 >= reference && observed * 2 <= reference * 3
    }
}

/// The centrifugal symbol has a hub radius of 14 within a radius-32 shell.
/// Check both axes separately. An inner rectangle inside an outer rectangle
/// is not a pump, even when a horizontal grid rule looks like a base.
pub(super) fn pump_rings(shell: (usize, usize), hub: (usize, usize)) -> bool {
    let axis = |outer: usize, inner: usize| {
        let nominal = outer * 14;
        (nominal * 2..=nominal * 5).contains(&(inner * 32 * 3))
    };
    axis(shell.0, hub.0) && axis(shell.1, hub.1)
}

/// Standard inactive command cell. Keep the source glyph and centre a square
/// *inside* the observed cell, including on non-square PDF rasterizations.
pub(super) struct Command {
    pub left: u32,
    pub top: u32,
    pub side: u32,
    pub stroke: u32,
}

impl Command {
    pub const BACKGROUND: [u8; 3] = [221; 3];
    pub const FOREGROUND: [u8; 3] = [0; 3];

    pub fn fit(width: u32, height: u32) -> Option<Self> {
        let size = width.min(height);
        let inset = (size / 14).max(1);
        let side = size.saturating_sub(inset * 2);
        (side >= 5).then_some(Self {
            left: width / 2 - side / 2,
            top: height / 2 - side / 2,
            side,
            stroke: (side / 18).max(1),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrected_valve_connections_rotate_around_the_drawing() {
        for (tag, y, start, end) in [
            ("HV-23", 24, 8, 72),
            ("BV-23", 26, 12, 76),
            ("TV-23", 70, 10, 78),
            ("V3W-23", 62, 10, 78),
        ] {
            let valve = Valve::candidate(tag).unwrap();
            let (w, h) = valve.view;
            assert_eq!(valve.ports(0), [(start, y), (end, y)]);
            assert_eq!(valve.ports(1), [(h - y, start), (h - y, end)]);
            assert_eq!(valve.ports(2), [(w - start, h - y), (w - end, h - y)]);
            assert_eq!(valve.ports(3), [(y, w - start), (y, w - end)]);
            for scale in [1, 3, 5] {
                assert!(valve.matches_body(
                    ((end - start) * scale) as usize,
                    (2 * valve.half_height * scale) as usize
                ));
            }
            assert!(!valve.matches_body(95, 8));
        }
        assert!(Valve::candidate("PI-23").is_none());
    }

    #[test]
    fn command_border_never_consumes_a_neighbour() {
        for (w, h) in [(8, 9), (38, 22), (32, 32), (45, 40)] {
            let c = Command::fit(w, h).unwrap();
            assert!(c.left > 0 && c.top > 0 && c.left + c.side < w && c.top + c.side < h);
            assert!(c.side > c.stroke * 2);
        }
        assert!(Command::fit(6, 6).is_none());
    }
}
