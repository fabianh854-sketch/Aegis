//! Leicht erratbare PINs. Wer eine fremde PIN rät, probiert zuerst Muster und Datumsangaben;
//! solche PINs lehnt Aegis deshalb ab.

/// Länge der PIN in Ziffern.
pub const PIN_LEN: usize = 6;

/// Häufig gewählte Zahlen, die keine der Regeln unten erfasst.
const WELL_KNOWN: [&str; 14] = [
    "102030", "100200", "112358", "123580", "124578", "131420", "135790", "141421", "142536", "161803", "201314",
    "246810", "271828", "314159",
];

/// Gerade Linien auf dem Ziffernblock; rückwärts zählen sie auch.
const KEYPAD_LINES: [&[u8]; 8] = [b"123", b"456", b"789", b"147", b"258", b"369", b"159", b"357"];

/// Warum diese PIN (genau 6 Ziffern) verboten ist, oder `None`, wenn sie erlaubt ist.
/// Das Format prüft der Aufrufer.
pub fn weakness(pin: &str) -> Option<&'static str> {
    let d = pin.as_bytes();
    if d.len() != PIN_LEN || !d.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut digits = d.to_vec();
    digits.sort_unstable();
    digits.dedup();
    if digits.len() <= 2 {
        return Some("höchstens zwei verschiedene Ziffern");
    }
    if d[..3] == d[3..] || d.chunks(2).all(|c| c[0] == c[1]) {
        return Some("Wiederholung");
    }
    if (1..10).any(|step| is_run(d, step)) || d.windows(5).any(|w| is_run(w, 1) || is_run(w, 9)) {
        return Some("Zahlenfolge");
    }
    if d.iter().eq(d.iter().rev()) {
        return Some("Spiegelzahl");
    }
    if d.chunks(3).all(|half| is_keypad_line(half) || is_run(half, 1) || is_run(half, 9)) {
        return Some("Tastenmuster");
    }
    if WELL_KNOWN.contains(&pin) {
        return Some("bekannte Zahl");
    }
    is_date(d).then_some("Datum")
}

/// Steigt jede Ziffer um `step`? Nach der 9 geht es bei 0 weiter, `step` 9 heißt also „um 1 fallend“.
fn is_run(d: &[u8], step: u8) -> bool {
    d.windows(2).all(|w| w[1] - b'0' == (w[0] - b'0' + step) % 10)
}

fn is_keypad_line(half: &[u8]) -> bool {
    KEYPAD_LINES.iter().any(|line| half == *line || half.iter().eq(line.iter().rev()))
}

/// TTMMJJ, JJMMTT, MMJJJJ oder JJJJMM (Jahre 1900 bis 2099).
fn is_date(d: &[u8]) -> bool {
    let two = |at: usize| (d[at] - b'0') * 10 + (d[at + 1] - b'0');
    let (a, b, c) = (two(0), two(2), two(4));
    let day_of = |day: u8, month: u8| {
        let days = match month {
            2 => 29,
            4 | 6 | 9 | 11 => 30,
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            _ => 0,
        };
        (1..=days).contains(&day)
    };
    let month = |m: u8| (1..=12).contains(&m);
    let century = |y: u8| y == 19 || y == 20;
    day_of(a, b) || day_of(c, b) || (month(a) && century(b)) || (century(a) && month(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_all(reason: &str, pins: &[&str]) {
        for pin in pins {
            assert_eq!(weakness(pin), Some(reason), "{pin}");
        }
    }

    #[test]
    fn at_most_two_different_digits() {
        assert_all(
            "höchstens zwei verschiedene Ziffern",
            &["000000", "121212", "111222", "100000", "696969", "111112"],
        );
    }

    #[test]
    fn repeated_blocks_and_pairs() {
        assert_all("Wiederholung", &["123123", "407407", "420420", "112233", "998811"]);
    }

    #[test]
    fn sequences_in_equal_steps() {
        assert_all("Zahlenfolge", &["123456", "654321", "789012", "098765", "135791", "246802", "147036"]);
    }

    #[test]
    fn five_digits_in_a_row() {
        assert_all("Zahlenfolge", &["123457", "912345", "543219"]);
    }

    #[test]
    fn mirrored() {
        assert_all("Spiegelzahl", &["123321", "480084", "907709"]);
    }

    #[test]
    fn keypad_patterns() {
        assert_all("Tastenmuster", &["147258", "159753", "159357", "789456", "963852", "123789", "012789"]);
    }

    #[test]
    fn dates() {
        // TTMMJJ, JJMMTT, MMJJJJ, JJJJMM
        assert_all("Datum", &["010190", "241205", "310785", "290200", "900131", "051987", "198705"]);
    }

    #[test]
    fn well_known_numbers() {
        assert_all("bekannte Zahl", &["112358", "314159", "271828", "102030", "246810", "135790", "142536"]);
    }

    #[test]
    fn other_pins_are_allowed() {
        for pin in ["482915", "739164", "123465", "320185", "310285", "870263", "608174"] {
            assert_eq!(weakness(pin), None, "{pin}");
        }
    }

    #[test]
    fn wrong_format_is_not_judged_here() {
        for pin in ["", "12345", "1234567", "12a456", "４８２９１５"] {
            assert_eq!(weakness(pin), None, "{pin}");
        }
    }

    /// Es müssen genug PINs übrig bleiben, damit Raten aussichtslos bleibt.
    #[test]
    fn most_pins_stay_allowed() {
        let blocked = (0..1_000_000).filter(|n| weakness(&format!("{n:06}")).is_some()).count();
        assert!((50_000..100_000).contains(&blocked), "{blocked} von 1.000.000 verboten");
    }
}
