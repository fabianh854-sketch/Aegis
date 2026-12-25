//! Netzwerkzugriff: ausschließlich über `C:\Windows\System32\curl.exe`.
//!
//! Langsam ist kein Fehler: Abgebrochen wird erst, wenn die Übertragung stockt. Große Dateien gehen nach
//! einem Abbruch dort weiter, wo sie aufgehört haben. Was zusammenkommt, prüft danach der Aufrufer anhand
//! von Prüfsumme oder Signatur; hier gilt nichts als vertrauenswürdig.

use std::{
    io::Read,
    process::{Command, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant},
};

use aegis_update::UpdateError;

/// Lädt eine URL vollständig in den Speicher.
pub trait Fetch {
    fn get(&self, url: &str, size: Size) -> Result<Vec<u8>, UpdateError>;
}

/// Wie viel Geduld ein Abruf verdient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    /// Release-Liste, Manifeste, Signaturen: Darauf wartet jemand, und ohne Netz soll das sofort feststehen.
    Small,
    /// Programmdateien, bis rund 20 MB.
    Large,
}

impl Size {
    /// Spätestens dann ist Schluss, damit ein absichtlich tröpfelnder Server niemanden endlos festhält.
    /// Für 20 MB reichen damit rund 12 kbit/s.
    fn deadline(self) -> Duration {
        match self {
            Self::Small => Duration::from_secs(10 * 60),
            Self::Large => Duration::from_secs(4 * 60 * 60),
        }
    }

    /// So viele Versuche hintereinander dürfen scheitern, ohne dass etwas dazukommt.
    fn tries(self) -> u32 {
        match self {
            Self::Small => 3,
            Self::Large => 10,
        }
    }

    /// Lohnt nach diesem Exit-Code von curl ein neuer Versuch?
    fn retries_after(self, code: Option<i32>) -> bool {
        match code {
            Some(5..=7) => self == Self::Large,
            Some(16 | 18 | 28 | 35 | 52 | 55 | 56 | 92) => true,
            _ => false,
        }
    }
}

/// Absoluter Pfad, damit kein fremdes `curl.exe` aus PATH oder dem Arbeitsordner startet.
const CURL_EXE: &str = r"C:\Windows\System32\curl.exe";
/// Obergrenze je Download: 64 MiB.
const MAX_FILESIZE: usize = 64 * 1024 * 1024;
/// Nur für die GitHub-API werden die API-Header gesendet.
const API_PREFIX: &str = "https://api.github.com/";
/// So oft wird nachgesehen, ob Aegis noch läuft.
const STOP_CHECK_EVERY: Duration = Duration::from_millis(250);

/// Lädt über das System-`curl.exe` (Schannel, nur HTTPS), bis `stop` gilt.
pub struct Curl<'a> {
    stop: &'a dyn Fn() -> bool,
    /// Bis dahin muss alles zusammen geladen sein, falls es eine Grenze gibt.
    until: Option<Instant>,
}

impl<'a> Curl<'a> {
    pub fn new(stop: &'a dyn Fn() -> bool) -> Self {
        Self { stop, until: None }
    }

    /// Alle Abrufe zusammen dauern höchstens `total`.
    pub fn within(self, total: Duration) -> Self {
        Self { until: Some(Instant::now() + total), ..self }
    }

    fn deadline(&self, size: Size) -> Duration {
        let left = self.until.map(|until| until.saturating_duration_since(Instant::now()));
        left.map_or(size.deadline(), |left| left.min(size.deadline()))
    }
}

/// Argumente für curl; die URL ist ein eigenes Argument nach `--url`, nie über eine Shell.
/// `offset`: So viele Bytes sind schon da. `time_left`: Restzeit bis zur Obergrenze.
fn curl_args(url: &str, offset: usize, time_left: Duration) -> Vec<String> {
    let mut args = vec![
        // Muss das erste Argument sein: keine .curlrc des Nutzers lesen.
        "-q",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--tlsv1.2",
        "--fail",
        "--location",
        "--silent",
        "--connect-timeout",
        "30",
        // Stillstand: 60 Sekunden lang weniger als 100 Bytes je Sekunde.
        "--speed-limit",
        "100",
        "--speed-time",
        "60",
    ];
    if url.starts_with(API_PREFIX) {
        args.extend(["--header", "Accept: application/vnd.github+json", "--header", "User-Agent: aegis-updater"]);
    }
    let mut args: Vec<String> = args.into_iter().map(String::from).collect();
    let mut option = |name: &str, value: String| args.extend([name.to_string(), value]);
    option("--max-filesize", MAX_FILESIZE.to_string());
    option("--max-time", time_left.as_secs().max(1).to_string());
    if offset > 0 {
        // Kann der Server das nicht, endet curl mit Code 33, statt von vorn zu liefern.
        option("--continue-at", offset.to_string());
    }
    option("--url", url.to_string());
    args
}

/// Fehlermeldung zum Exit-Code von curl. Der Text von curl selbst wird nicht übernommen: Er kann
/// Fremdes enthalten (z. B. den Host einer Weiterleitung) und erscheint in der Oberfläche.
fn curl_error(code: Option<i32>) -> UpdateError {
    let reason = match code {
        Some(5..=7) => "keine Verbindung zu GitHub",
        Some(18 | 52 | 55 | 56 | 92) => "Verbindung abgebrochen",
        Some(22) => "GitHub hat die Anfrage abgelehnt",
        Some(TIMED_OUT) => "Zeitüberschreitung",
        Some(35 | 51 | 58 | 60 | 77 | 80) => "sichere Verbindung fehlgeschlagen",
        Some(TOO_LARGE) => "Datei zu groß",
        _ => "Abruf fehlgeschlagen",
    };
    let code = code.map_or_else(|| "?".to_string(), |c| c.to_string());
    UpdateError::Network(format!("{reason} (curl-Code {code})"))
}

const TIMED_OUT: i32 = 28;
const TOO_LARGE: i32 = 63;

fn stopped() -> UpdateError {
    UpdateError::Network("Aegis wurde beendet".into())
}

/// Wie ein Versuch endet.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Done,
    /// Exit-Code von curl.
    Failed(Option<i32>),
    /// Mehr als [`MAX_FILESIZE`].
    TooLarge,
    Stopped,
}

/// Eine Verbindung; in Tests eine nach Drehbuch.
trait Transfer {
    /// Ein Versuch: hängt an `received` an, was ab dessen Ende noch fehlt.
    fn run(&self, received: &mut Vec<u8>, time_left: Duration) -> Result<End, UpdateError>;
    fn elapsed(&self) -> Duration;
    /// `false`: Aegis wurde inzwischen beendet.
    fn pause(&self, time: Duration) -> bool;
}

/// `deadline`: So lange darf es insgesamt dauern.
fn load(transfer: &impl Transfer, size: Size, deadline: Duration) -> Result<Vec<u8>, UpdateError> {
    const LONGEST_PAUSE: u64 = 60;
    let mut received = Vec::new();
    let mut idle_tries = 0;
    loop {
        let time_left = deadline.saturating_sub(transfer.elapsed());
        if time_left.is_zero() {
            return Err(curl_error(Some(TIMED_OUT)));
        }
        let before = received.len();
        let code = match transfer.run(&mut received, time_left)? {
            End::Done => return Ok(received),
            End::TooLarge => return Err(curl_error(Some(TOO_LARGE))),
            End::Stopped => return Err(stopped()),
            End::Failed(code) => code,
        };
        // Der Server setzt nicht fort (33) oder lehnt den Rest ab (22): einmal ganz von vorn.
        let cannot_continue = before > 0 && matches!(code, Some(22 | 33));
        if !cannot_continue && !size.retries_after(code) {
            return Err(curl_error(code));
        }
        let progress = size == Size::Large && received.len() > before;
        idle_tries = if progress { 1 } else { idle_tries + 1 };
        if idle_tries >= size.tries() {
            return Err(curl_error(code));
        }
        // Kleine Dateien immer von vorn: Wird das Manifest gerade erneuert, passten die Teile nicht zusammen.
        if cannot_continue || size == Size::Small {
            received.clear();
        }
        if !transfer.pause(Duration::from_secs((1 << (idle_tries - 1).min(6)).min(LONGEST_PAUSE))) {
            return Err(stopped());
        }
    }
}

/// Startet `command` und hängt seine Ausgabe an `received` an, insgesamt höchstens `limit` Bytes.
fn pump(
    mut command: Command,
    received: &mut Vec<u8>,
    limit: usize,
    stop: &dyn Fn() -> bool,
) -> Result<End, UpdateError> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Kein Konsolenfenster für curl, der Updater läuft ohne Konsole.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let failed = |e: std::io::Error| UpdateError::Network(format!("curl.exe konnte nicht starten: {e}"));
    let mut child = command.spawn().map_err(failed)?;
    let mut stdout = child.stdout.take().ok_or_else(|| failed(std::io::ErrorKind::BrokenPipe.into()))?;

    // Lesen blockiert, solange nichts kommt. Ein eigener Thread, damit `stop` trotzdem sofort wirkt; er endet
    // mit der Pipe oder sobald hier niemand mehr zuhört.
    let (sender, chunks) = mpsc::sync_channel::<Vec<u8>>(4);
    std::thread::spawn(move || {
        let mut buffer = vec![0; 64 * 1024];
        while let Ok(n @ 1..) = stdout.read(&mut buffer) {
            if sender.send(buffer[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let early_end = loop {
        if stop() {
            break Some(End::Stopped);
        }
        match chunks.recv_timeout(STOP_CHECK_EVERY) {
            Ok(chunk) if received.len() + chunk.len() > limit => break Some(End::TooLarge),
            Ok(chunk) => received.extend_from_slice(&chunk),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };
    if early_end.is_some() {
        let _ = child.kill(); // schon beendet: auch gut
    }
    let status = child.wait().map_err(|e| UpdateError::Io(e.to_string()))?;
    Ok(early_end.unwrap_or(if status.success() { End::Done } else { End::Failed(status.code()) }))
}

struct CurlTransfer<'a> {
    url: &'a str,
    stop: &'a dyn Fn() -> bool,
    started: Instant,
}

impl Transfer for CurlTransfer<'_> {
    fn run(&self, received: &mut Vec<u8>, time_left: Duration) -> Result<End, UpdateError> {
        let mut command = Command::new(CURL_EXE);
        command.args(curl_args(self.url, received.len(), time_left));
        pump(command, received, MAX_FILESIZE, self.stop)
    }

    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn pause(&self, time: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < time {
            if (self.stop)() {
                return false;
            }
            std::thread::sleep(STOP_CHECK_EVERY);
        }
        true
    }
}

impl Fetch for Curl<'_> {
    fn get(&self, url: &str, size: Size) -> Result<Vec<u8>, UpdateError> {
        load(&CurlTransfer { url, stop: self.stop, started: Instant::now() }, size, self.deadline(size))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    const ASSET: &str = "https://github.com/fabianh854-sketch/Aegis/releases/download/v0.2.0/aegis.exe";

    fn args(url: &str, offset: usize) -> Vec<String> {
        curl_args(url, offset, Duration::from_secs(90))
    }

    fn has(args: &[String], pair: [&str; 2]) -> bool {
        args.windows(2).any(|w| w == pair)
    }

    #[test]
    fn curl_args_are_hardened() {
        let args = args(ASSET, 0);
        // -q muss das erste Argument sein, sonst liest curl doch eine .curlrc.
        assert_eq!(args[0], "-q");
        for pair in [["--proto", "=https"], ["--proto-redir", "=https"], ["--max-filesize", "67108864"]] {
            assert!(has(&args, pair), "{pair:?} fehlt in {args:?}");
        }
        for flag in ["--tlsv1.2", "--fail", "--location", "--silent"] {
            assert!(args.iter().any(|a| a == flag), "{flag} fehlt in {args:?}");
        }
        assert_eq!(&args[args.len() - 2..], ["--url", ASSET]);
        assert!(!args.iter().any(|a| a == "--header"), "Header nur für die API");
    }

    #[test]
    fn curl_gives_up_on_standstill_and_at_the_deadline() {
        let args = args(ASSET, 0);
        for pair in
            [["--connect-timeout", "30"], ["--speed-limit", "100"], ["--speed-time", "60"], ["--max-time", "90"]]
        {
            assert!(has(&args, pair), "{pair:?} fehlt in {args:?}");
        }
        // 0 hieße für curl: ohne Grenze.
        assert!(has(&curl_args(ASSET, 0, Duration::from_millis(1)), ["--max-time", "1"]));
    }

    #[test]
    fn curl_continues_only_after_received_data() {
        assert!(!args(ASSET, 0).iter().any(|a| a == "--continue-at"));
        assert!(has(&args(ASSET, 4711), ["--continue-at", "4711"]));
    }

    #[test]
    fn curl_errors_have_fixed_texts() {
        for (code, text) in [
            (Some(6), "Netzwerkfehler: keine Verbindung zu GitHub (curl-Code 6)"),
            (Some(18), "Netzwerkfehler: Verbindung abgebrochen (curl-Code 18)"),
            (Some(22), "Netzwerkfehler: GitHub hat die Anfrage abgelehnt (curl-Code 22)"),
            (Some(28), "Netzwerkfehler: Zeitüberschreitung (curl-Code 28)"),
            (Some(99), "Netzwerkfehler: Abruf fehlgeschlagen (curl-Code 99)"),
            (None, "Netzwerkfehler: Abruf fehlgeschlagen (curl-Code ?)"),
        ] {
            assert_eq!(curl_error(code).to_string(), text);
        }
    }

    #[test]
    fn curl_args_api_headers() {
        let url = "https://api.github.com/repos/fabianh854-sketch/Aegis/releases";
        let args = args(url, 0);
        assert!(has(&args, ["--header", "Accept: application/vnd.github+json"]));
        assert!(has(&args, ["--header", "User-Agent: aegis-updater"]));
        assert_eq!(&args[args.len() - 2..], ["--url", url]);
    }

    /// Verbindung nach Drehbuch: je Versuch die gelieferten Daten und wie er endet.
    struct Line<'a> {
        script: RefCell<Vec<(&'a [u8], End)>>,
        offsets: RefCell<Vec<usize>>,
        /// So lange dauert jeder Versuch.
        takes: Duration,
        clock: Cell<Duration>,
        pauses: RefCell<Vec<u64>>,
        stop_in_pause: bool,
    }

    impl<'a> Line<'a> {
        fn new(script: &[(&'a [u8], End)]) -> Self {
            Self {
                script: RefCell::new(script.iter().rev().copied().collect()),
                offsets: RefCell::default(),
                takes: Duration::ZERO,
                clock: Cell::default(),
                pauses: RefCell::default(),
                stop_in_pause: false,
            }
        }
    }

    impl Transfer for Line<'_> {
        fn run(&self, received: &mut Vec<u8>, _: Duration) -> Result<End, UpdateError> {
            self.offsets.borrow_mut().push(received.len());
            self.clock.set(self.clock.get() + self.takes);
            // Das letzte Ereignis wiederholt sich.
            let mut script = self.script.borrow_mut();
            let (data, end) = if script.len() > 1 { script.pop().unwrap() } else { script[0] };
            received.extend_from_slice(data);
            Ok(end)
        }

        fn elapsed(&self) -> Duration {
            self.clock.get()
        }

        fn pause(&self, time: Duration) -> bool {
            self.pauses.borrow_mut().push(time.as_secs());
            self.clock.set(self.clock.get() + time);
            !self.stop_in_pause
        }
    }

    fn try_load(line: &Line, size: Size) -> Result<Vec<u8>, UpdateError> {
        load(line, size, size.deadline())
    }

    const BROKEN: End = End::Failed(Some(18));
    const STALLED: End = End::Failed(Some(28));
    const OFFLINE: End = End::Failed(Some(6));
    const REFUSED: End = End::Failed(Some(22));

    #[test]
    fn a_broken_download_goes_on_where_it_stopped() {
        let line = Line::new(&[(b"abc", BROKEN), (b"", OFFLINE), (b"de", STALLED), (b"f", End::Done)]);
        assert_eq!(try_load(&line, Size::Large).unwrap(), b"abcdef");
        assert_eq!(*line.offsets.borrow(), [0, 3, 3, 5]);
    }

    #[test]
    fn a_small_file_starts_over_so_two_versions_never_mix() {
        let line = Line::new(&[(b"alt", BROKEN), (b"neues", End::Done)]);
        assert_eq!(try_load(&line, Size::Small).unwrap(), b"neues");
        assert_eq!(*line.offsets.borrow(), [0, 0]);
    }

    #[test]
    fn a_server_that_cannot_continue_starts_over() {
        for refused in [End::Failed(Some(33)), REFUSED] {
            let line = Line::new(&[(b"abc", BROKEN), (b"", refused), (b"abcdef", End::Done)]);
            assert_eq!(try_load(&line, Size::Large).unwrap(), b"abcdef");
            assert_eq!(*line.offsets.borrow(), [0, 3, 0]);
        }
    }

    #[test]
    fn without_any_progress_it_ends_with_the_last_error() {
        for (size, tries) in [(Size::Small, 3), (Size::Large, 10)] {
            let line = Line::new(&[(b"", STALLED)]);
            assert_eq!(try_load(&line, size), Err(curl_error(Some(28))));
            assert_eq!(line.offsets.borrow().len(), tries);
        }
        // Die Pausen wachsen, damit auch ein Neustart des Routers dazwischen passt.
        let line = Line::new(&[(b"", OFFLINE)]);
        assert_eq!(try_load(&line, Size::Large), Err(curl_error(Some(6))));
        assert_eq!(*line.pauses.borrow(), [1, 2, 4, 8, 16, 32, 60, 60, 60]);
    }

    #[test]
    fn progress_renews_the_patience() {
        let mut script = vec![(&b"x"[..], BROKEN); 40];
        script.push((b"y", End::Done));
        assert_eq!(try_load(&Line::new(&script), Size::Large).unwrap().len(), 41);
    }

    #[test]
    fn some_errors_are_final_at_once() {
        // Ohne Netz soll der Startbildschirm nicht warten; eine Ablehnung ändert sich nicht.
        for (size, end) in [
            (Size::Small, OFFLINE),
            (Size::Small, REFUSED),
            (Size::Large, REFUSED),
            (Size::Large, End::Failed(Some(60))),
            (Size::Large, End::Failed(None)),
        ] {
            let line = Line::new(&[(b"", end)]);
            let End::Failed(code) = end else { unreachable!() };
            assert_eq!(try_load(&line, size), Err(curl_error(code)), "{end:?}");
            assert_eq!(line.offsets.borrow().len(), 1, "{end:?}");
        }
        let line = Line::new(&[(b"", End::TooLarge)]);
        assert_eq!(try_load(&line, Size::Large), Err(curl_error(Some(63))));
    }

    #[test]
    fn a_trickling_server_cannot_hold_it_forever() {
        let line = Line { takes: Duration::from_secs(600), ..Line::new(&[(b"x", BROKEN)]) };
        assert_eq!(try_load(&line, Size::Large), Err(curl_error(Some(28))));
        assert!(line.elapsed() < Duration::from_secs(4 * 3600 + 700), "{:?}", line.elapsed());
        // Kleine Dateien fangen jedes Mal von vorn an: Da ist ein Teil kein Fortschritt.
        let line = Line::new(&[(b"x", BROKEN)]);
        assert_eq!(try_load(&line, Size::Small), Err(curl_error(Some(18))));
        assert_eq!(line.offsets.borrow().len(), 3);
    }

    #[test]
    fn a_total_limit_covers_all_requests_together() {
        let limited = Curl::new(&|| false).within(Duration::from_secs(180));
        for size in [Size::Small, Size::Large] {
            assert!(limited.deadline(size) <= Duration::from_secs(180));
            assert_eq!(Curl::new(&|| false).deadline(size), size.deadline());
        }
        // Aufgebraucht: Der nächste Abruf beginnt gar nicht erst.
        let used_up = Curl::new(&|| false).within(Duration::ZERO);
        assert_eq!(used_up.get(ASSET, Size::Small), Err(curl_error(Some(28))));
    }

    #[test]
    fn closing_aegis_ends_it_during_transfer_and_pause() {
        let line = Line::new(&[(b"abc", End::Stopped)]);
        assert_eq!(try_load(&line, Size::Large), Err(stopped()));
        let line = Line { stop_in_pause: true, ..Line::new(&[(b"abc", BROKEN)]) };
        assert_eq!(try_load(&line, Size::Large), Err(stopped()));
        assert_eq!(line.offsets.borrow().len(), 1);
    }

    /// Dieses Testprogramm als Ersatz für curl.
    fn own_exe(args: &[&str]) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(args);
        command
    }

    #[test]
    fn output_is_appended_and_limited() {
        let mut received = b"vorher".to_vec();
        let end = pump(own_exe(&["--list"]), &mut received, 1 << 20, &|| false).unwrap();
        assert_eq!(end, End::Done);
        assert!(received.starts_with(b"vorher") && received.len() > 100);

        let mut received = b"vorher".to_vec();
        assert_eq!(pump(own_exe(&["--list"]), &mut received, 50, &|| false).unwrap(), End::TooLarge);
        assert!(received.len() <= 50);

        let failed = pump(own_exe(&["--unbekannt"]), &mut Vec::new(), 1 << 20, &|| false).unwrap();
        assert!(matches!(failed, End::Failed(Some(_))), "{failed:?}");
    }

    #[test]
    #[ignore = "wird nur von silent_transfer_is_killed gestartet"]
    fn sleeper() {
        std::thread::sleep(Duration::from_secs(20));
    }

    #[test]
    fn silent_transfer_is_killed_when_aegis_closes() {
        let start = Instant::now();
        let command = own_exe(&["--ignored", "--exact", "fetch::tests::sleeper"]);
        let stop = || start.elapsed() > Duration::from_millis(300);
        assert_eq!(pump(command, &mut Vec::new(), 1 << 20, &stop).unwrap(), End::Stopped);
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
