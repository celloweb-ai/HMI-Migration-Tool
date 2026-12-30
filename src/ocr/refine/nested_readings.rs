//! A tiled read can leave a second removable token inside an already
//! complete reading. Resolve only the exact position of the repeated ink.
use super::*;
use crate::domain_profile::ASUO;

fn automatic(r: &Region) -> bool {
    reliable(r) && !r.removal_requested && r.review_choice.is_none()
}

fn same_line(a: BoxN, b: BoxN) -> bool {
    a.h.min(b.h) >= a.h.max(b.h) * 0.75 && (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() <= b.h * 0.16
}

fn timer_suffix(part: &Region, whole: &Region) -> bool {
    let a = part.rect;
    let b = whole.rect;
    whole.kind == Kind::Status
        && whole.remove
        && automatic(whole)
        && same_line(a, b)
        && a.x > b.x
        && a.x + a.w <= b.x + b.w
        && b.x + b.w - a.x - a.w < b.w * 0.06
        && (b.w * 0.5..=b.w * 0.78).contains(&a.w)
        && numeric::is_dynamic_timer_text(&whole.text)
        && whole
            .text
            .split_once(':')
            .is_some_and(|(_, tail)| tail == part.text)
}

fn interior_digit(part: &Region, whole: &Region, rows: &[Region]) -> bool {
    if whole.kind != Kind::Value
        || !whole.remove
        || !whole.numeric_only
        || !whole.independently_confirmed
        || !automatic(whole)
    {
        return false;
    }
    let (Some(a), Some(b)) = (part.number_bbox, whole.number_bbox) else {
        return false;
    };
    let text = whole.text.as_bytes();
    if !same_line(a, b)
        || a.x <= b.x
        || a.x + a.w >= b.x + b.w
        || text.len() < 3
        || !text.contains(&b'.') && !text.contains(&b',')
        || !numeric::is_standalone_numeric(&whole.text)
    {
        return false;
    }
    // A decimal point usually uses less width than a digit. Confine the
    // smaller read to one matching interior character, away from both ends.
    let step = b.w / text.len() as f32;
    let center = (a.x + a.w * 0.5 - b.x) / step;
    if !(step * 0.5..=step * 1.5).contains(&a.w)
        || !(1..text.len() - 1)
            .any(|i| text[i] == part.text.as_bytes()[0] && (center - i as f32 - 0.5).abs() <= 0.5)
    {
        return false;
    }
    rows.iter().any(|u| {
        u.kind == Kind::Unit
            && !u.remove
            && u.independently_confirmed
            && automatic(u)
            && numeric::is_known_unit(&u.text)
            && same_line(u.rect, whole.rect)
            && (0.0..=step).contains(&(u.rect.x - b.x - b.w))
    })
}

// A decimal inside a tag can actually be the hyphen between its two
// numeric groups. Require both complete tag spellings at the same place.
fn identifier_tail(part: &Region, rows: &[Region]) -> bool {
    let Some((left, right)) = part.text.split_once('.') else {
        return false;
    };
    let digits = |s: &str| s.bytes().all(|c| c.is_ascii_digit());
    if !(3..=6).contains(&left.len())
        || !(2..=3).contains(&right.len())
        || !digits(left)
        || !digits(right)
    {
        return false;
    }
    let a = part.rect;
    let is_tag = |t: &Region| {
        let b = t.rect;
        t.kind == Kind::Tag
            && automatic(t)
            && !t.remove
            && same_line(a, b)
            && a.x > b.x + b.w * 0.2
            && (a.x + a.w - b.x - b.w).abs() <= b.w * 0.04
    };
    rows.iter().any(|first| {
        if !is_tag(first) {
            return false;
        }
        let Some((prefix, tail)) = first.text.split_once('-') else {
            return false;
        };
        if !(2..=6).contains(&prefix.len())
            || !prefix.bytes().all(|c| c.is_ascii_uppercase())
            || tail != part.text
        {
            return false;
        }
        let expected = format!("{prefix}-{left}-{right}");
        rows.iter().any(|other| {
            is_tag(other) && first.rect.iou(other.rect) >= 0.85 && other.text == expected
        })
    })
}

pub(super) fn prune(rows: &mut Vec<Region>) {
    let mut retired = HashSet::new();
    for (index, r) in rows.iter().enumerate() {
        // The first character of an independently read ASUO badge can
        // otherwise create a fictitious current unit at its left edge.
        if r.kind == Kind::Unit
            && r.text.trim() == "A"
            && automatic(r)
            && !r.independently_confirmed
            && !r.remove
            && rows.iter().any(|badge| {
                let (a, b) = (r.rect, badge.rect);
                badge.kind == Kind::Status
                    && badge.text.trim() == ASUO
                    && badge.independently_confirmed
                    && reliable(badge)
                    && !badge.remove
                    && same_line(a, b)
                    && (a.x - b.x).abs() <= b.w * 0.04
                    && (0.16..=0.32).contains(&(a.w / b.w))
            })
        {
            retired.insert(index);
            continue;
        }
        if !r.remove || !automatic(r) {
            continue;
        }
        let redundant = match r.kind {
            Kind::Value if r.numeric_only && r.independently_confirmed => {
                if r.text.len() == 1 && r.text.as_bytes()[0].is_ascii_digit() {
                    rows.iter().any(|whole| interior_digit(r, whole, rows))
                } else {
                    identifier_tail(r, rows)
                }
            }
            Kind::Status if r.text.len() == 5 && numeric::is_dynamic_timer_text(&r.text) => {
                rows.iter().any(|whole| timer_suffix(r, whole))
            }
            _ => false,
        };
        if redundant {
            retired.insert(index);
        }
    }
    let mut index = 0;
    rows.retain(|_| {
        index += 1;
        !retired.contains(&(index - 1))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: Kind, text: &str, x: f32, w: f32) -> Region {
        let rect = BoxN {
            x,
            y: 0.4,
            w,
            h: 0.04,
        };
        Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            confidence: Some(0.99),
            remove: matches!(kind, Kind::Value | Kind::Status),
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then_some(rect),
            independently_confirmed: kind != Kind::Status,
            manual: false,
            removal_requested: false,
            review_choice: None,
        }
    }

    fn unchanged(mut rows: Vec<Region>) {
        let count = rows.len();
        prune(&mut rows);
        assert_eq!(rows.len(), count);
    }

    #[test]
    fn badge_initial_cannot_claim_a_current_unit_or_hide_a_real_one() {
        let mut badge = row(Kind::Status, "ASUO", 0.4, 0.12);
        badge.independently_confirmed = true;
        badge.remove = false;
        badge.review_choice = Some(ReviewChoice::Keep);
        let mut a = row(Kind::Unit, "A", 0.4, 0.03);
        unchanged(vec![a.clone(), badge.clone()]);
        a.independently_confirmed = false;
        let mut rows = vec![a.clone(), badge.clone()];
        prune(&mut rows);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].uid, badge.uid);
        a.review_choice = Some(ReviewChoice::Keep);
        unchanged(vec![a.clone(), badge.clone()]);
        a.review_choice = None;
        a.rect.x -= 0.04;
        unchanged(vec![a, badge]);
    }

    #[test]
    fn decimal_owns_one_matching_interior_digit_only_with_its_unit() {
        let mut whole = row(Kind::Value, "0.06", 0.2, 0.16);
        whole.number_bbox = Some(BoxN {
            y: 0.407,
            h: 0.022,
            ..whole.rect
        });
        let mut digit = row(Kind::Value, "0", 0.265, 0.045);
        digit.rect.y = 0.405;
        digit.rect.h = 0.024;
        digit.number_bbox = Some(digit.rect);
        let unit = row(Kind::Unit, "Bar", 0.377, 0.1);
        let rows = vec![digit, unit, whole];
        let mut result = rows.clone();
        prune(&mut result);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].uid, rows[1].uid);
        assert_eq!(result[1].uid, rows[2].uid);
        unchanged(vec![rows[0].clone(), rows[2].clone()]);
        for n in 0..3 {
            let mut manual = rows.clone();
            manual[n].manual = true;
            unchanged(manual);
            let mut reviewed = rows.clone();
            reviewed[n].review_choice = Some(ReviewChoice::Keep);
            unchanged(reviewed);
        }
        let mut independent = rows.clone();
        independent[0].text = "6".into();
        unchanged(independent);
        let mut adjacent = rows.clone();
        adjacent[0].rect.x = 0.15;
        adjacent[0].number_bbox = Some(adjacent[0].rect);
        unchanged(adjacent);
        let mut weak = rows;
        weak[2].independently_confirmed = false;
        unchanged(weak);
    }

    #[test]
    fn full_timer_owns_only_its_aligned_same_text_suffix() {
        let timer = row(Kind::Status, "01:00:00", 0.2, 0.25);
        let suffix = row(Kind::Status, "00:00", 0.307, 0.137);
        let rows = vec![timer, suffix];
        let mut result = rows.clone();
        prune(&mut result);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].text, "01:00:00");
        assert!(!result[0].independently_confirmed);
        for (text, x) in [("00:01", 0.307), ("00:00", 0.255), ("00:00", 0.451)] {
            unchanged(vec![rows[0].clone(), row(Kind::Status, text, x, 0.137)]);
        }
        let mut kept = rows.clone();
        kept[1].review_choice = Some(ReviewChoice::Keep);
        unchanged(kept);
        let mut uncertain = rows.clone();
        uncertain[0].confidence = Some(0.65);
        unchanged(uncertain);
        let mut manual = rows;
        manual[0].manual = true;
        unchanged(manual);
    }

    #[test]
    fn numeric_tag_tail_needs_two_complete_coincident_spellings() {
        let n = row(Kind::Value, "2238.09", 0.3, 0.14);
        let a = row(Kind::Tag, "ESDV-2238.09", 0.2, 0.245);
        let b = row(Kind::Tag, "ESDV-2238-09", 0.202, 0.241);
        let rows = vec![a, n, b];
        let mut result = rows.clone();
        prune(&mut result);
        assert_eq!(result.len(), 2);
        assert!(result.iter().all(|r| r.kind == Kind::Tag && !r.remove));
        unchanged(rows[..2].to_vec());
        let mut distinct = rows.clone();
        distinct[2].text = "ESDV-2238-08".into();
        unchanged(distinct);
        let mut separate = rows.clone();
        separate[1].rect.x = 0.45;
        unchanged(separate);
        let mut reviewed = rows;
        reviewed[1].removal_requested = true;
        unchanged(reviewed);
    }
}
