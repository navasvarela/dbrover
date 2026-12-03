//! Matching a name against a few typed letters, as completion and Quick open do: the letters
//! in order, each skip landing on the start of a word.

/// How well `label` matches what was typed, lower being better: 0 when it starts with it
/// (ignoring case); otherwise 1 plus the characters skipped, when its letters appear in order
/// with each skip landing on the start of a word of the name (`cid` in `customer_id`, not
/// `cus` in `cume_dist`). `None` if it doesn't match.
pub fn match_quality(label: &str, prefix: &str) -> Option<usize> {
    let label: Vec<char> = label.to_lowercase().chars().collect();
    let prefix: Vec<char> = prefix.to_lowercase().chars().collect();
    if label.starts_with(&prefix) {
        return Some(0);
    }
    let starts_word = |index: usize| index == 0 || !label[index - 1].is_alphanumeric();
    let mut at = 0;
    let mut skipped = 0;
    for (index, want) in prefix.iter().enumerate() {
        if label.get(at) == Some(want) && (index > 0 || at == 0) {
            at += 1;
            continue;
        }
        let found =
            (at + 1..label.len()).find(|&next| starts_word(next) && label[next] == *want)?;
        if index == 0 {
            return None;
        }
        skipped += found - at;
        at = found + 1;
    }
    Some(1 + skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_beat_word_start_skips_and_other_skips_dont_match() {
        let cases = [
            ("customer_id", "cu", Some(0)),
            ("CUSTOMER", "cu", Some(0)),
            ("customer_id", "cid", Some(9)),
            ("created_id", "cid", Some(8)),
            ("order_items", "ordit", Some(4)),
            ("order_item_total", "oit", Some(6)),
            ("customer_id", "cus_d", None),
            ("cume_dist", "cus", None),
            ("orders", "rders", None),
            ("anything", "", Some(0)),
        ];
        for (label, typed, quality) in cases {
            assert_eq!(match_quality(label, typed), quality, "{typed} in {label}");
        }
    }
}
