//! Die Zwischenablage nur in einem eigenen, kurzen Prozess anfassen.
//!
//! Windows legt für jeden Text, den ein Prozess in die Zwischenablage gibt oder von dort liest, eine Kopie
//! in dessen Speicher an. Gelöscht wird sie nie, nur irgendwann überschrieben, und Aegis darf sie laut
//! Windows nicht selbst überschreiben. Deshalb startet sich `aegis.exe` dafür kurz selbst: Mit dem Ende
//! dieses Prozesses ist auch dessen Speicher weg. Der Text kommt über eine Pipe, nie über die Befehlszeile,
//! die andere Programme sehen könnten.

use std::{
    ffi::OsString,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use zeroize::Zeroizing;

use crate::clipboard::Backend;

const SET: &str = "--clipboard-set";
const GET: &str = "--clipboard-get";
const CLEAR: &str = "--clipboard-clear";
const CLEAR_ALWAYS: &str = "--clipboard-clear-always";

/// Eigene Codes statt 0 und 1: Ein anderes Programm oder ein älteres Aegis unter demselben Pfad darf nicht
/// als „erledigt“ gelten.
const DONE: i32 = 71;
const NOT_POSSIBLE: i32 = 72;

/// So lange darf der Prozess brauchen, bevor Aegis ihn beendet und es selbst versucht.
const PATIENCE: Duration = Duration::from_secs(3);

/// Im gestarteten Prozess: führt den Auftrag aus und gibt den Exit-Code zurück. `None`: normaler Start.
pub fn serve(
    args: &[OsString],
    mut input: impl Read,
    mut output: impl Write,
    clipboard: &mut impl Backend,
) -> Option<i32> {
    let order = args.first()?.to_str().filter(|order| [SET, GET, CLEAR, CLEAR_ALWAYS].contains(order))?;
    let mut text = Zeroizing::new(String::new());
    let done = input.read_to_string(&mut text).is_ok()
        && match order {
            SET => clipboard.set_secret(&text).is_ok(),
            GET => clipboard
                .read()
                .map(Zeroizing::new)
                .is_some_and(|text| output.write_all(text.as_bytes()).and_then(|()| output.flush()).is_ok()),
            _ => clipboard.clear_own(&text, order == CLEAR_ALWAYS),
        };
    Some(if done { DONE } else { NOT_POSSIBLE })
}

/// In Aegis: gibt jeden Auftrag an einen eigenen Prozess. Startet der nicht, geht es wie früher direkt.
pub struct ProcessClipboard<D: Backend> {
    program: Option<PathBuf>,
    direct: D,
}

impl<D: Backend> ProcessClipboard<D> {
    pub fn new(direct: D) -> Self {
        Self { program: std::env::current_exe().ok(), direct }
    }

    /// Antwort des Prozesses, `Err`, wenn der Auftrag nicht ging. `None`: Der Prozess lief nicht oder kennt
    /// den Auftrag nicht.
    fn ask(&self, order: &str, text: &str) -> Option<Result<String, ()>> {
        match run(self.program.as_deref()?, order, text)? {
            (DONE, answer) => String::from_utf8(answer).ok().map(Ok),
            (NOT_POSSIBLE, _) => Some(Err(())),
            _ => None,
        }
    }
}

/// Startet `program` (keine Shell, kein PATH), gibt ihm `text` und wartet auf Exit-Code und Antwort.
fn run(program: &Path, order: &str, text: &str) -> Option<(i32, Vec<u8>)> {
    let mut child = Command::new(program)
        .arg(order)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdin.take()?;
    let mut answer = child.stdout.take()?;
    std::thread::scope(|scope| {
        // Daneben schreiben und lesen: Nimmt der Prozess nichts an oder endet er nicht, bliebe Aegis sonst
        // hier hängen. Mit seinem Ende bricht beides ab.
        scope.spawn(move || pipe.write_all(text.as_bytes()));
        let answer = scope.spawn(move || {
            let mut bytes = Vec::new();
            answer.read_to_end(&mut bytes).map(|_| bytes)
        });
        let until = Instant::now() + PATIENCE;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => return Some((status.code()?, answer.join().ok()?.ok()?)),
                Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(2)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
    })
}

impl<D: Backend> Backend for ProcessClipboard<D> {
    fn set_secret(&mut self, text: &str) -> Result<(), ()> {
        match self.ask(SET, text) {
            Some(answer) => answer.map(|_| ()),
            None => self.direct.set_secret(text),
        }
    }
    fn read(&mut self) -> Option<String> {
        match self.ask(GET, "") {
            Some(answer) => answer.ok(),
            None => self.direct.read(),
        }
    }
    fn clear(&mut self) -> bool {
        self.direct.clear()
    }
    fn clear_own(&mut self, text: &str, always: bool) -> bool {
        let order = if always { CLEAR_ALWAYS } else { CLEAR };
        match self.ask(order, text) {
            Some(answer) => answer.is_ok(),
            None => self.direct.clear_own(text, always),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        content: String,
        unreadable: bool,
        fail_set: bool,
    }

    impl Backend for Fake {
        fn set_secret(&mut self, text: &str) -> Result<(), ()> {
            if self.fail_set {
                return Err(());
            }
            self.content = text.to_string();
            Ok(())
        }
        fn read(&mut self) -> Option<String> {
            (!self.unreadable).then(|| self.content.clone())
        }
        fn clear(&mut self) -> bool {
            self.content.clear();
            true
        }
    }

    fn order(arg: &str, input: &[u8], fake: &mut Fake) -> Option<i32> {
        serve(&[arg.into()], input, std::io::sink(), fake)
    }

    #[test]
    fn a_normal_start_is_not_an_order() {
        let mut fake = Fake::default();
        assert_eq!(serve(&[], &b""[..], std::io::sink(), &mut fake), None);
        assert_eq!(order("--anderes", b"", &mut fake), None);
    }

    #[test]
    fn sets_the_text_from_the_pipe() {
        let mut fake = Fake::default();
        assert_eq!(order(SET, "Schlüssel 7".as_bytes(), &mut fake), Some(DONE));
        assert_eq!(fake.content, "Schlüssel 7");
        fake.fail_set = true;
        assert_eq!(order(SET, b"neu", &mut fake), Some(NOT_POSSIBLE));
        assert_eq!(order(SET, b"\xff", &mut fake), Some(NOT_POSSIBLE));
    }

    #[test]
    fn gives_the_text_back_over_the_pipe() {
        let mut fake = Fake { content: "Schlüssel 7".into(), ..Default::default() };
        let mut out = Vec::new();
        assert_eq!(serve(&[GET.into()], &b""[..], &mut out, &mut fake), Some(DONE));
        assert_eq!(out, "Schlüssel 7".as_bytes());
        fake.unreadable = true;
        assert_eq!(serve(&[GET.into()], &b""[..], &mut out, &mut fake), Some(NOT_POSSIBLE));
    }

    #[test]
    fn clears_only_the_own_text() {
        let mut fake = Fake { content: "pw".into(), ..Default::default() };
        assert_eq!(order(CLEAR, b"anderes", &mut fake), Some(DONE));
        assert_eq!(fake.content, "pw");
        assert_eq!(order(CLEAR_ALWAYS, b"anderes", &mut fake), Some(DONE));
        assert_eq!(fake.content, "pw");
        assert_eq!(order(CLEAR, b"pw", &mut fake), Some(DONE));
        assert_eq!(fake.content, "");
    }

    #[test]
    fn unreadable_content_is_cleared_only_when_locking() {
        let mut fake = Fake { content: "pw".into(), unreadable: true, ..Default::default() };
        assert_eq!(order(CLEAR, b"pw", &mut fake), Some(NOT_POSSIBLE));
        assert_eq!(fake.content, "pw");
        assert_eq!(order(CLEAR_ALWAYS, b"pw", &mut fake), Some(DONE));
        assert_eq!(fake.content, "");
    }

    /// Fehlt das Programm oder versteht es den Auftrag nicht, darf die Zwischenablage nicht ausfallen.
    #[test]
    fn without_the_process_the_clipboard_is_used_directly() {
        // Das Testprogramm selbst kennt die Aufträge nicht und endet mit einem anderen Code.
        for program in [None, Some("gibt-es-nicht.exe".into()), std::env::current_exe().ok()] {
            let mut clipboard = ProcessClipboard { program, direct: Fake::default() };
            assert_eq!(clipboard.set_secret("pw"), Ok(()));
            assert_eq!(clipboard.read().as_deref(), Some("pw"));
            assert!(clipboard.clear_own("pw", false));
            assert_eq!(clipboard.direct.content, "");
        }
    }
}
