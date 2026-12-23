/// ISO 6346 maritime container number validator & check-digit generator.
/// Format: 3-letter owner code + 1 category letter (U/J/Z) + 6 serial digits + 1 check digit.
/// Example: MSKU9070323, CSQU3054383.
fn char_value(ch: char) -> Option<u32> {
    if let Some(d) = ch.to_digit(10) {
        return Some(d);
    }
    if !ch.is_ascii_uppercase() {
        return None;
    }
    // ISO 6346 assigns A=10, skipping multiples of 11 (11, 22, 33)
    let mut val = 10u32;
    for letter in 'A'..='Z' {
        if val.is_multiple_of(11) {
            val += 1;
        }
        if letter == ch {
            return Some(val);
        }
        val += 1;
    }
    None
}

pub fn compute_check_digit(prefix10: &str) -> Option<u32> {
    let upper = prefix10.trim().to_ascii_uppercase();
    let chars: Vec<char> = upper.chars().collect();
    if chars.len() != 10 {
        return None;
    }
    for c in &chars[0..4] {
        if !c.is_ascii_uppercase() {
            return None;
        }
    }
    for c in &chars[4..10] {
        if !c.is_ascii_digit() {
            return None;
        }
    }

    let mut sum = 0u32;
    for (idx, c) in chars.iter().enumerate() {
        let v = char_value(*c)?;
        sum += v * (1u32 << idx);
    }
    let rem = sum % 11;
    Some(if rem == 10 { 0 } else { rem })
}

pub fn validate_container_no(code: &str) -> bool {
    let upper = code.trim().to_ascii_uppercase();
    if upper.len() != 11 {
        return false;
    }
    let Some(expected) = compute_check_digit(&upper[0..10]) else {
        return false;
    };
    let Some(actual) = upper.chars().nth(10).and_then(|c| c.to_digit(10)) else {
        return false;
    };
    expected == actual
}

pub fn make_valid_container_no(prefix4: &str, serial6: u32) -> String {
    let prefix10 = format!("{}{:06}", prefix4.to_ascii_uppercase(), serial6 % 1_000_000);
    let check = compute_check_digit(&prefix10).unwrap_or(0);
    format!("{}{}", prefix10, check)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_canonical_iso_6346_numbers_and_rejects_bad_digits() {
        // CSQU3054383 is the canonical ISO 6346 specification example
        assert!(validate_container_no("CSQU3054383"));
        assert!(validate_container_no(" csqu3054383 "));
        assert!(!validate_container_no("CSQU3054384"));
        assert!(!validate_container_no("SHORT123"));
        assert!(!validate_container_no("123U3054383"));
        assert!(!validate_container_no("CSQU30543AB"));
    }

    #[test]
    fn handles_remainder_ten_check_digit_mapping_to_zero() {
        // Find a serial where sum % 11 == 10 and verify check digit maps to 0
        let mut found_rem_ten = false;
        for serial in 0..500u32 {
            let prefix10 = format!("MSKU{:06}", serial);
            let chars: Vec<char> = prefix10.chars().collect();
            let sum: u32 = chars
                .iter()
                .enumerate()
                .map(|(i, c)| char_value(*c).unwrap() * (1u32 << i))
                .sum();
            if sum % 11 == 10 {
                found_rem_ten = true;
                assert_eq!(compute_check_digit(&prefix10), Some(0));
                let full = make_valid_container_no("MSKU", serial);
                assert!(full.ends_with('0'));
                assert!(validate_container_no(&full));
                break;
            }
        }
        assert!(found_rem_ten, "expected at least one remainder-10 serial");
    }

    #[test]
    fn generator_produces_always_valid_11_char_codes() {
        for serial in [0u32, 1, 907032, 999999] {
            let code = make_valid_container_no("CMAU", serial);
            assert_eq!(code.len(), 11);
            assert!(validate_container_no(&code));
        }
    }
}
