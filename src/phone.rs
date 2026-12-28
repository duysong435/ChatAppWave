//! Phone numbers as the server keeps them: `+`, the country, the number.

/// Numbers written without a country are Vietnamese.
const COUNTRY: &str = "84";

/// `None`: not a whole phone number.
pub(crate) fn normalize(text: &str) -> Option<String> {
    let text = text.trim();
    if text.chars().any(|c| !c.is_ascii_digit() && !" +-.()/\u{a0}".contains(c)) {
        return None;
    }
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let number = if text.starts_with('+') {
        digits
    } else if let Some(foreign) = digits.strip_prefix("00") {
        foreign.to_owned()
    } else if let Some(local) = digits.strip_prefix('0') {
        // 9 digits after the 0 for a mobile phone, 10 for a landline.
        if !(9..=10).contains(&local.len()) {
            return None;
        }
        format!("{COUNTRY}{local}")
    } else if digits.starts_with(COUNTRY) && digits.len() == 11 {
        digits
    } else {
        return None;
    };
    ((8..=15).contains(&number.len()) && !number.starts_with('0')).then(|| format!("+{number}"))
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn the_ways_to_write_a_number_are_one() {
        for text in ["0912345678", "091 234 56 78", "(091) 234-5678", "+84 912.345.678", "0084912345678", "84912345678"] {
            assert_eq!(normalize(text).as_deref(), Some("+84912345678"), "{text}");
        }
        assert_eq!(normalize("+1 415 555 0100").as_deref(), Some("+14155550100"));
    }

    #[test]
    fn what_is_no_number_is_refused() {
        for text in ["", "113", "0912", "lan", "lan0912345678", "912345678", "*101#", "+0912345678"] {
            assert_eq!(normalize(text), None, "{text}");
        }
    }
}
