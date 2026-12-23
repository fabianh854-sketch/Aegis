//! Leicht erratbare PINs. Wer eine fremde PIN rät, probiert zuerst Muster und Datumsangaben;
//! solche PINs lehnt Aegis deshalb ab.

/// So viele Ziffern braucht eine PIN mindestens.
pub const PIN_MIN: usize = 6;
/// So viele Ziffern darf eine PIN höchstens haben.
pub const PIN_MAX: usize = 12;

/// Häufig gewählte Zahlen mit 6 Ziffern, die keine der Regeln unten erfasst.
const WELL_KNOWN: [&str; 14] = [
    "102030", "100200", "112358", "123580", "124578", "131420", "135790", "141421", "142536", "161803", "201314",
    "246810", "271828", "314159",
];

/// Bekannte Zahlenreihen für PINs ab 7 Ziffern. Verboten ist jeder Anfang davon.
const WELL_KNOWN_LONG: [&str; 14] = [
    "100200300400",
    "102030405060",
    "112358132134",
    "123581321345",
    "123698745", // Spirale auf dem Ziffernblock
    "135791113151",
    "141421356237",
    "147896325", // Spirale auf dem Ziffernblock
    "161803398874",
    "246810121416",
    "271828182845",
    "314159265358",
    "1314520",
    "5201314",
];

/// Gerade Linien auf dem Ziffernblock; rückwärts zählen sie auch.
const KEYPAD_LINES: [&[u8]; 8] = [b"123", b"456", b"789", b"147", b"258", b"369", b"159", b"357"];

/// Hat die PIN die richtige Form: 6 bis 12 Ziffern?
pub fn is_well_formed(pin: &str) -> bool {
    (PIN_MIN..=PIN_MAX).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Warum diese PIN verboten ist, oder `None`, wenn sie erlaubt ist.
/// Die Form prüft der Aufrufer mit [`is_well_formed`].
///
/// Neue Regeln dürfen keine PIN verbieten, die bisher erlaubt war: Wer sie benutzt, müsste sonst
/// eine neue festlegen.
pub fn weakness(pin: &str) -> Option<&'static str> {
    let d = pin.as_bytes();
    if !is_well_formed(pin) {
        return None;
    }
    let mut digits = d.to_vec();
    digits.sort_unstable();
    digits.dedup();
    if digits.len() <= 2 {
        return Some("höchstens zwei verschiedene Ziffern");
    }
    let repeats = (1..=d.len() / 2).any(|block| d[block..] == d[..d.len() - block]);
    if repeats || d.chunk_by(|a, b| a == b).all(|same| same.len() >= 2) {
        return Some("Wiederholung");
    }
    if (1..10).any(|step| is_run(d, step)) || d.windows(d.len() - 1).any(is_count) {
        return Some("Zahlenfolge");
    }
    if d.iter().eq(d.iter().rev()) {
        return Some("Spiegelzahl");
    }
    if is_pattern(d, 1) {
        return Some("Tastenmuster");
    }
    if WELL_KNOWN.contains(&pin) || (d.len() > PIN_MIN && WELL_KNOWN_LONG.iter().any(|long| long.starts_with(pin))) {
        return Some("bekannte Zahl");
    }
    is_date(d).then_some("Datum")
}

/// Steigt jede Ziffer um `step`? Nach der 9 geht es bei 0 weiter, `step` 9 heißt also „um 1 fallend“.
fn is_run(d: &[u8], step: u8) -> bool {
    d.windows(2).all(|w| w[1] - b'0' == (w[0] - b'0' + step) % 10)
}

/// Um 1 steigend oder um 1 fallend.
fn is_count(d: &[u8]) -> bool {
    is_run(d, 1) || is_run(d, 9)
}

fn is_keypad_line(d: &[u8]) -> bool {
    KEYPAD_LINES.iter().any(|line| d == *line || d.iter().eq(line.iter().rev()))
}

/// Besteht `d` nur aus Linien auf dem Ziffernblock und Zahlenfolgen ab 3 Ziffern? Dazwischen dürfen
/// `spare` einzelne Ziffern stehen: Sie machen das Raten kaum schwerer.
fn is_pattern(d: &[u8], spare: usize) -> bool {
    d.is_empty()
        || (3..=d.len()).any(|n| (is_keypad_line(&d[..n]) || is_count(&d[..n])) && is_pattern(&d[n..], spare))
        || (spare > 0 && is_pattern(&d[1..], spare - 1))
}

/// Datum mit 6 Ziffern (TTMMJJ, JJMMTT, MMJJJJ, JJJJMM), 7 (TMMJJJJ, TTMJJJJ) oder 8 (TTMMJJJJ,
/// JJJJMMTT). Ausgeschriebene Jahre von 1900 bis 2099.
fn is_date(d: &[u8]) -> bool {
    let one = |at: usize| d[at] - b'0';
    let two = |at: usize| one(at) * 10 + one(at + 1);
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
    match d.len() {
        6 => {
            let (a, b, c) = (two(0), two(2), two(4));
            day_of(a, b) || day_of(c, b) || (month(a) && century(b)) || (century(a) && month(c))
        }
        7 => century(two(3)) && (day_of(one(0), two(1)) || day_of(two(0), one(2))),
        8 => (century(two(4)) && day_of(two(0), two(2))) || (century(two(0)) && day_of(two(6), two(4))),
        _ => false,
    }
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
        for pin in ["", "12345", "1234567890123", "12a456", "４８２９１５"] {
            assert_eq!(weakness(pin), None, "{pin}");
        }
    }

    #[test]
    fn longer_pins_follow_the_same_rules() {
        assert_all("höchstens zwei verschiedene Ziffern", &["0000000", "12121212", "111111222222"]);
        assert_all("Wiederholung", &["1231231", "48294829", "1122333", "111222333", "482915482915"]);
        assert_all("Zahlenfolge", &["1234567", "87654321", "1357913", "12345679", "123456789012", "901234567890"]);
        assert_all("Spiegelzahl", &["4829284", "12344321", "482915519284"]);
        assert_all("Tastenmuster", &["1472583", "147258369", "147369258", "12347890", "7894561230", "123456987654"]);
        assert_all("bekannte Zahl", &["3141592", "314159265358", "11235813", "12369874", "5201314", "102030405060"]);
    }

    #[test]
    fn dates_with_a_full_year() {
        // TTMMJJJJ, JJJJMMTT, TMMJJJJ und TTMJJJJ
        assert_all("Datum", &["24121987", "19871224", "01052003", "1051990", "2411987"]);
    }

    #[test]
    fn other_long_pins_are_allowed() {
        for pin in ["4829153", "48291537", "739164208", "123458207", "35132087", "24122187", "482915739164"] {
            assert_eq!(weakness(pin), None, "{pin}");
        }
    }

    /// Alle 6-stelligen PINs, die es schon gibt, müssen weiter gelten: Es bleibt genau bei den 72.330 verbotenen.
    #[test]
    fn rules_for_six_digits_stay_the_same() {
        let blocked = (0..1_000_000).filter(|n| weakness(&format!("{n:06}")).is_some()).count();
        assert_eq!(blocked, 72_330);
    }

    /// Es müssen auch mit mehr Ziffern fast alle PINs erlaubt bleiben.
    #[test]
    fn most_longer_pins_stay_allowed() {
        for len in 7..=12 {
            // Gleichmäßig verteilte Stichprobe
            let pins = (0..100_000_u64).map(|i| i * 618_033_988_749 % 10_u64.pow(len));
            let blocked = pins.filter(|n| weakness(&format!("{n:0len$}", len = len as usize)).is_some()).count();
            assert!(blocked < 3_000, "{len} Ziffern: {blocked} von 100.000 verboten");
        }
    }
}
