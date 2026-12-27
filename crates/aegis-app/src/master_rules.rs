//! Leicht erratbare Master-Passwörter. Wer eine kopierte Tresordatei knacken will, probiert zuerst
//! häufige Wörter, Namen, Zahlenreihen und Tastaturmuster samt den üblichen Anhängseln durch. Solche
//! Passwörter lehnt Aegis beim Anlegen und Ändern ab.

use zeroize::Zeroizing;

use crate::pin_rules;

/// Häufige Wörter aus bekannt gewordenen Passwörtern, klein geschrieben, eines pro Zeile.
/// Herkunft und Auswahl stehen am Anfang der Datei; diese Zeilen beginnen mit `#`.
const COMMON_WORDS: &str = include_str!("../assets/haeufige-woerter.txt");

/// Reihen auf der Tastatur und im Alphabet; rückwärts zählen sie auch.
const ROWS: [&str; 24] = [
    "abcdefghijklmnopqrstuvwxyz",
    "12345678901234567890",
    "qwertzuiop",
    "qwertyuiop",
    "azertyuiop",
    "asdfghjkl",
    "yxcvbnm",
    "zxcvbnm",
    "1qay2wsx3edc4rfv5tgb6zhn7ujm8ik9ol",
    "1qaz2wsx3edc4rfv5tgb6yhn7ujm8ik9ol",
    "1q2w3e4r5t6z7u8i9o0p",
    "1q2w3e4r5t6y7u8i9o0p",
    "q1w2e3r4t5z6u7i8o9p0",
    "q1w2e3r4t5y6u7i8o9p0",
    "qaywsxedcrfvtgbzhnujm",
    "qazwsxedcrfvtgbyhnujm",
    "a1s2d3f4g5h6j7k8l9",
    "1a2s3d4f5g6h7j8k9l",
    "y1x2c3v4b5n6m7",
    "z1x2c3v4b5n6m7",
    "a1b2c3d4e5f6g7h8i9",
    "1a2b3c4d5e6f7g8h9i",
    "!\"§$%&/()=",
    "!@#$%^&*()",
];

/// Ab so vielen Zeichen zählt eine Reihe oder Wiederholung als Muster.
const MIN_PATTERN: usize = 3;
/// Es zählt nur der Anfang. So bleibt die Prüfung auch bei sehr langem Text sofort fertig.
const MAX_CHARS: usize = 64;

// So viel trägt jeder Teil des Passworts dazu bei, dass es schwer zu erraten ist.
const DIGIT: usize = 1;
const CHARACTER: usize = 2;
/// Reihe, Wiederholung, Jahr oder Datum, egal wie lang.
const PATTERN: usize = 2;
/// Reihe oder Wiederholung aus nur 3 Zeichen: Die kommt auch in zufälligen Passwörtern vor.
const SHORT_PATTERN: usize = 3;
/// Das mit Abstand häufigste Anhängsel. Es zählt trotz 3 Zeichen wie ein langes Muster.
const USUAL_ADDITION: [char; 3] = ['1', '2', '3'];
const WORD: usize = 4;
/// Zuschlag für Muster und Wörter mit ungewöhnlicher Großschreibung („pAsSwort“).
const ODD_CASE: usize = 2;
/// So viel muss zusammenkommen: etwa 7 zufällige Buchstaben, 15 zufällige Ziffern oder 4 häufige Wörter.
/// Zufällige Passwörter aus allen Zeichenarten bleiben mit 12 Zeichen so gut wie nie darunter.
const ENOUGH: usize = 13;

/// Ist das Passwort leicht zu erraten? Die Länge prüft der Aufrufer.
///
/// Zerlegt es in Muster, häufige Wörter und einzelne Zeichen und nimmt die Zerlegung, die am
/// wenigsten Versuche braucht. Gute Passwörter dürfen also auch Wörter und Zahlenreihen enthalten.
pub fn is_guessable(password: &str) -> bool {
    let (text, upper) = simplified(password);
    let rows: Vec<Vec<char>> =
        ROWS.iter().flat_map(|row| [row.chars().collect(), row.chars().rev().collect()]).collect();
    let words: Vec<&str> = COMMON_WORDS.lines().filter(|line| !line.starts_with('#')).collect();
    // `best[n]`: Punkte der ersten `n` Zeichen
    let mut best = vec![usize::MAX; text.len() + 1];
    best[0] = 0;
    for at in 0..text.len() {
        let (before, rest) = text.split_at(at);
        let mut piece = |len: usize, points: usize| {
            let odd = if has_usual_case(&upper[at..at + len]) { 0 } else { ODD_CASE };
            best[at + len] = best[at + len].min(best[at] + points + odd);
        };
        piece(1, single(before, rest[0]));
        for len in MIN_PATTERN..=longest_pattern(&text, at, &rows) {
            let short = len == MIN_PATTERN && !rest.starts_with(&USUAL_ADDITION);
            piece(len, if short { SHORT_PATTERN } else { PATTERN });
        }
        let digits = leading_digits(rest);
        if !before.last().is_some_and(char::is_ascii_digit) && is_date(&rest[..digits]) {
            piece(digits, PATTERN);
        }
        for word in &words {
            if starts_with_word(rest, word) {
                piece(word.len(), WORD);
            }
        }
    }
    best[text.len()] < ENOUGH
}

/// Klein geschrieben und mit ausgeschriebenen Umlauten, wie in der Wortliste. Dazu für jedes Zeichen,
/// ob es ursprünglich groß war.
fn simplified(password: &str) -> (Zeroizing<Vec<char>>, Zeroizing<Vec<bool>>) {
    // Ein Zeichen kann zu höchstens drei werden.
    let mut text = Zeroizing::new(Vec::with_capacity(3 * MAX_CHARS));
    let mut upper = Zeroizing::new(Vec::with_capacity(3 * MAX_CHARS));
    for original in password.chars().take(MAX_CHARS) {
        for c in original.to_lowercase() {
            match c {
                'ä' => text.extend(['a', 'e']),
                'ö' => text.extend(['o', 'e']),
                'ü' => text.extend(['u', 'e']),
                'ß' => text.extend(['s', 's']),
                c => text.push(c),
            }
        }
        upper.resize(text.len(), original.is_uppercase());
    }
    (text, upper)
}

/// Alles klein, alles groß oder nur der Anfang groß?
fn has_usual_case(upper: &[bool]) -> bool {
    upper.iter().all(|&u| u) || !upper.iter().skip(1).any(|&u| u)
}

/// Punkte für ein einzelnes Zeichen. Verdoppelte Zeichen und wiederkehrende Trennzeichen bringen nichts.
fn single(before: &[char], c: char) -> usize {
    if before.last() == Some(&c) || (!c.is_alphanumeric() && before.contains(&c)) {
        0
    } else if c.is_ascii_digit() {
        DIGIT
    } else {
        CHARACTER
    }
}

/// Länge der längsten Reihe oder Wiederholung ab `at`. Jeder kürzere Anfang davon ist auch eine.
fn longest_pattern(text: &[char], at: usize, rows: &[Vec<char>]) -> usize {
    let rest = &text[at..];
    let same = |other: &[char]| rest.iter().zip(other).take_while(|(a, b)| a == b).count();
    let row = rows.iter().flat_map(|row| (0..row.len()).map(|from| same(&row[from..]))).max();
    let repeat = (0..at).map(|from| same(&text[from..])).max();
    row.max(repeat).unwrap_or(0)
}

fn leading_digits(text: &[char]) -> usize {
    text.iter().take_while(|c| c.is_ascii_digit()).count()
}

/// Steht dort nur ein Jahr von 1900 bis 2099 oder eine Zahl, die auch als PIN verboten wäre, z. B. ein Datum?
fn is_date(digits: &[char]) -> bool {
    let digits = Zeroizing::new(digits.iter().collect::<String>());
    (digits.len() == 4 && (digits.starts_with("19") || digits.starts_with("20")))
        || pin_rules::weakness(&digits).is_some()
}

/// Beginnt der Text mit dem Wort, auch mit ähnlichen Zeichen geschrieben („P4$$w0rt“)?
fn starts_with_word(text: &[char], word: &str) -> bool {
    text.len() >= word.len() && word.chars().zip(text).all(|(letter, &c)| c == letter || looks_like(c, letter))
}

fn looks_like(c: char, letter: char) -> bool {
    matches!(
        (c, letter),
        ('0', 'o') | ('1' | '!', 'i' | 'l') | ('3', 'e') | ('4' | '@', 'a') | ('5' | '$', 's') | ('7', 't')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_guessable(passwords: &[&str]) {
        for password in passwords {
            assert!(is_guessable(password), "{password}");
        }
    }

    fn assert_allowed(passwords: &[&str]) {
        for password in passwords {
            assert!(!is_guessable(password), "{password}");
        }
    }

    #[test]
    fn sequences_and_keyboard_patterns() {
        assert_guessable(&[
            "123456789012",
            "210987654321",
            "abcdefghijkl",
            "qwertzuiopas",
            "QWERTYuiop123",
            "1q2w3e4r5t6z",
            "1qay2wsx3edc",
            "yxcvbnm12345",
            "a1b2c3d4e5f6",
            "!\"§$%&/()=12",
        ]);
    }

    #[test]
    fn repetitions() {
        assert_guessable(&["aaaaaaaaaaaa", "abababababab", "Xk4!Xk4!Xk4!", "aabbccddeeff", "------------"]);
    }

    #[test]
    fn common_words_with_the_usual_additions() {
        assert_guessable(&[
            "Passwort1234",
            "passwort2026!",
            "Schmetterling",
            "Waschmaschine",
            "Sonnenschein1!",
            "MeinPasswort2026",
            "Hallo-Hallo-1",
            "ichliebedich",
            "Masterpasswort",
            "Sommer2026!!!",
        ]);
    }

    #[test]
    fn two_common_words_with_123() {
        assert_guessable(&[
            "KlasseBurgerking123!",
            "KlasseBurgerking!123",
            "Klasse123Burgerking!",
            "123KlasseBurgerking!",
            "KlasseBurgerking123!!",
        ]);
    }

    #[test]
    fn letters_replaced_by_similar_characters() {
        assert_guessable(&["P4$$w0rt2026", "5onnen5chein", "Schlüssel123", "$chm3tt3r1ing"]);
    }

    #[test]
    fn names_with_dates() {
        assert_guessable(&["Stefan24121987", "24.12.1987Anna", "Thomas010190!", "15082003Julia"]);
    }

    #[test]
    fn numbers_only_need_more_digits() {
        assert_guessable(&["739164208551", "7391642085513", "+49 151 23456789"]);
        assert_allowed(&["73916420857139460285"]);
    }

    #[test]
    fn good_passwords_are_allowed() {
        assert_allowed(&[
            "Kx7demo42Wqb",
            "tv9!mRz#2pLw",
            "hvzkqmwtrbnd",
            "Kiesel Lampe Drache Ofen",
            "correct horse battery staple",
            "MeinHundFrisstGernBlaueSocken",
            "Unser Kater klaut jeden Dienstag Käse",
            // Ein Muster verdirbt kein sonst gutes Passwort.
            "tv9!mRz#2pLw123456",
        ]);
    }

    /// Feste Beispiele aus dem Generator mit 12 Zeichen, in denen zufällig Reihen, Dopplungen oder viele
    /// Ziffern stehen. Fest, damit der Test nicht vom Zufall abhängt.
    #[test]
    fn random_passwords_with_chance_patterns_are_allowed() {
        assert_allowed(&["LKj3!hjTTyXC", "SxsW(5LG8h(e", "XzZ7i7t3n]6V", "NHi7Uy5tnNW2", "tv9!m123#pLw"]);
    }

    #[test]
    fn odd_case_does_not_save_a_single_word() {
        assert_guessable(&["pAsSwOrT1234", "sChMeTtErLiNg"]);
    }

    #[test]
    fn very_long_input_stays_fast() {
        let start = std::time::Instant::now();
        assert!(is_guessable(&"a".repeat(100_000)));
        assert!(start.elapsed() < std::time::Duration::from_secs(1));
    }
}
