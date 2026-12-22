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
        if val % 11 == 0 {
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
    fn validates_real_iso_6346_numbers() {
        // CSQU3054383 is the canonical ISO 6346 specification example
        assert!(validate_container_no("CSQU3054383"));
        assert!(!validate_container_no("CSQU3054384"));
        assert!(!validate_container_no("SHORT123"));

        let generated = make_valid_container_no("MSKU", 907032);
        assert!(validate_container_no(&generated));
    }
}
