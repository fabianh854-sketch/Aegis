//! Zählt falsche Eingaben im Sperrbildschirm und legt Wartezeiten fest, für die PIN im Speicher und
//! für das Master-Passwort dauerhaft. Begrenzt außerdem, wie lange die PIN gilt.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

/// So viele falsche Eingaben sind bis zur nächsten Wartezeit erlaubt.
pub const TRIES_PER_STEP: u32 = 5;
const MINUTE: Duration = Duration::from_secs(60);
/// Wartezeit nach je [`TRIES_PER_STEP`] falschen Eingaben. Nach der letzten Wartezeit und noch
/// einmal so vielen falschen PINs hilft nur noch das Master-Passwort.
pub const WAITS: [Duration; 7] = [
    MINUTE,
    Duration::from_secs(3 * 60),
    Duration::from_secs(10 * 60),
    Duration::from_secs(30 * 60),
    Duration::from_secs(2 * 60 * 60),
    Duration::from_secs(8 * 60 * 60),
    Duration::from_secs(24 * 60 * 60),
];
/// So lange nach der letzten Eingabe des Master-Passworts gilt die PIN.
pub const PIN_VALID_FOR: Duration = Duration::from_secs(8 * 60 * 60);

/// Folge einer falschen PIN.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum PinFailure {
    /// Noch `left` Versuche, dann folgt `then` Wartezeit (`None`: dann ist die PIN gesperrt).
    Retry { left: u32, then: Option<Duration> },
    /// Erst nach dieser Zeit darf wieder eine PIN eingegeben werden.
    Wait(Duration),
    /// Nur noch das Master-Passwort hilft.
    Blocked,
}

/// Falsche PINs seit dem letzten Entsperren.
#[derive(Default)]
pub struct PinGuard {
    failures: u32,
    wait_until: Option<Instant>,
}

impl PinGuard {
    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// Zählt eine falsche PIN und sagt, wie es weitergeht.
    pub fn fail(&mut self, now: Instant) -> PinFailure {
        self.failures += 1;
        let step = (self.failures / TRIES_PER_STEP) as usize;
        let in_step = self.failures % TRIES_PER_STEP;
        if self.blocked() {
            return PinFailure::Blocked;
        }
        if in_step == 0 {
            let wait = WAITS[step - 1];
            self.wait_until = Some(now + wait);
            return PinFailure::Wait(wait);
        }
        PinFailure::Retry { left: TRIES_PER_STEP - in_step, then: WAITS.get(step).copied() }
    }

    /// Alle Stufen verbraucht: Nur noch das Master-Passwort hilft.
    pub fn blocked(&self) -> bool {
        (self.failures / TRIES_PER_STEP) as usize > WAITS.len()
    }

    /// Verbleibende Wartezeit, falls gerade keine PIN angenommen wird.
    pub fn waiting(&self, now: Instant) -> Option<Duration> {
        time_left(self.wait_until, now)
    }

    /// Richtige PIN oder richtiges Master-Passwort: von vorn zählen.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Zeitpunkt, zu dem zuletzt das Master-Passwort eingegeben wurde.
#[derive(Clone, Copy)]
pub struct MasterEntered {
    at: Instant,
    clock: SystemTime,
}

impl MasterEntered {
    pub fn new(at: Instant, clock: SystemTime) -> Self {
        Self { at, clock }
    }

    /// Wie lange die PIN noch gilt; `None`, wenn wieder das Master-Passwort nötig ist.
    pub fn pin_valid_for(&self, now: Instant, clock: SystemTime) -> Option<Duration> {
        // `Instant` kann im Standby stehen bleiben, die Uhr lässt sich verstellen: Es zählt,
        // was länger ist. Eine zurückgestellte Uhr zählt nicht.
        let by_clock = clock.duration_since(self.clock).unwrap_or_default();
        let passed = now.duration_since(self.at).max(by_clock);
        PIN_VALID_FOR.checked_sub(passed).filter(|left| !left.is_zero())
    }
}

/// Folge eines falschen Master-Passworts.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum MasterFailure {
    /// Noch `left` Versuche, dann folgt `then` Wartezeit (`None`: dann wird der Tresor gelöscht).
    Retry {
        left: u32,
        then: Option<Duration>,
    },
    Wait(Duration),
    /// Der Tresor ist zu löschen (nur, wenn das in den Einstellungen eingeschaltet ist).
    Destroy,
}

/// Falsche Master-Passwörter seit dem letzten Entsperren. Zähler und Ende der Wartezeit stehen neben
/// dem Tresor auf der Platte, damit ein Neustart sie nicht zurücksetzt. Das bremst Raten am Gerät;
/// wer die Tresordatei kopiert, umgeht es.
#[derive(Default)]
pub struct MasterAttempts {
    count: u32,
    wait_until: Option<Instant>,
    /// Die Datei ließ sich nicht schreiben: Dann gilt der Stand im Speicher.
    unsaved: bool,
}

impl MasterAttempts {
    /// Fehlt die Datei oder ist sie nicht lesbar, beginnt der Zähler bei 0.
    pub fn load(vault: &Path, now: Instant, clock: SystemTime) -> Self {
        Self::read(vault, now, clock).unwrap_or_default()
    }

    /// Dateiinhalt: Zähler, Leerzeichen, Ende der Wartezeit in Unix-Sekunden (0: keine).
    fn read(vault: &Path, now: Instant, clock: SystemTime) -> Option<Self> {
        let text = fs::read_to_string(tries_path(vault)).ok()?;
        let (count, until) = text.trim().split_once(' ')?;
        let (count, until) = (count.parse().ok()?, until.parse::<u64>().ok()?);
        // Höchstens die Wartezeit der Stufe, auch wenn jemand die Uhr zurückgestellt hat.
        let left = Duration::from_secs(until.saturating_sub(unix_seconds(clock)));
        let wait = master_wait(count).unwrap_or_default().min(left);
        Some(Self { count, wait_until: (!wait.is_zero()).then(|| now + wait), unsaved: false })
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    /// Verbleibende Wartezeit, falls gerade kein Master-Passwort angenommen wird.
    pub fn waiting(&self, now: Instant) -> Option<Duration> {
        time_left(self.wait_until, now)
    }

    /// Vor jedem Versuch aufrufen: Übernimmt den Stand aus der Datei, falls ein zweites Aegis-Fenster
    /// inzwischen Fehlversuche gezählt oder entsperrt hat (dann fehlt die Datei).
    pub fn refresh(&mut self, vault: &Path, now: Instant, clock: SystemTime) {
        let stored = Self::load(vault, now, clock);
        // Gleicher Stand: die eigene Wartezeit behalten, sie hängt nicht an der verstellbaren Uhr.
        if stored.count > self.count || (stored.count < self.count && !self.unsaved) {
            *self = stored;
        }
    }

    /// Vor der Prüfung aufrufen, samt möglicher Wartezeit: Wer die App währenddessen beendet,
    /// spart sich so weder den Versuch noch das Warten.
    pub fn begin(&mut self, vault: &Path, now: Instant, clock: SystemTime) {
        self.count = self.count.saturating_add(1);
        let wait = master_wait(self.count);
        self.wait_until = wait.map(|d| now + d);
        self.save(vault, wait.map_or(0, |d| unix_seconds(clock + d)));
    }

    /// Der Versuch lag nicht am Passwort (z. B. Datei nicht lesbar) und zählt nicht.
    pub fn cancel(&mut self, vault: &Path) {
        self.count = self.count.saturating_sub(1);
        self.wait_until = None;
        self.save(vault, 0);
    }

    /// Entsperrt: von vorn zählen.
    pub fn clear(&mut self, vault: &Path) {
        *self = Self::default();
        self.save(vault, 0);
    }

    /// Wie es nach dem gerade gezählten falschen Passwort weitergeht.
    pub fn failure(&self, delete_vault: bool) -> MasterFailure {
        if delete_vault {
            return match TRIES_PER_STEP.saturating_sub(self.count) {
                0 => MasterFailure::Destroy,
                left => MasterFailure::Retry { left, then: None },
            };
        }
        match master_wait(self.count) {
            Some(wait) => MasterFailure::Wait(wait),
            None => {
                let left = TRIES_PER_STEP - self.count % TRIES_PER_STEP;
                MasterFailure::Retry { left, then: master_wait(self.count + left) }
            }
        }
    }

    /// Lässt sich die Datei nicht schreiben, zählt die laufende App im Speicher weiter.
    fn save(&mut self, vault: &Path, until: u64) {
        let path = tries_path(vault);
        let result =
            if self.count == 0 { fs::remove_file(path) } else { fs::write(path, format!("{} {until}", self.count)) };
        self.unsaved = result.is_err_and(|e| e.kind() != ErrorKind::NotFound);
    }
}

/// Wartezeit nach genau `count` falschen Master-Passwörtern. Nach der letzten Stufe bleibt es bei
/// deren Dauer: Dauerhaft gesperrt wäre der Tresor sonst auch für den Besitzer verloren.
fn master_wait(count: u32) -> Option<Duration> {
    if count == 0 || !count.is_multiple_of(TRIES_PER_STEP) {
        return None;
    }
    let step = (count / TRIES_PER_STEP) as usize;
    Some(WAITS[step.min(WAITS.len()) - 1])
}

fn time_left(until: Option<Instant>, now: Instant) -> Option<Duration> {
    let left = until?.saturating_duration_since(now);
    (!left.is_zero()).then_some(left)
}

fn unix_seconds(clock: SystemTime) -> u64 {
    clock.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `vault.aegis` → `vault.aegis.tries`
fn tries_path(vault: &Path) -> PathBuf {
    let mut name = vault.as_os_str().to_owned();
    name.push(".tries");
    PathBuf::from(name)
}

/// „60 Sekunden“, „3 Minuten“, „2 Stunden“, „1 Tag“.
pub fn duration_text(d: Duration) -> String {
    let secs = d.as_secs();
    let (n, one, many) = match secs {
        s if s >= 86_400 => (s / 86_400, "Tag", "Tage"),
        s if s >= 3_600 => (s / 3_600, "Stunde", "Stunden"),
        s if s > 60 => (s / 60, "Minute", "Minuten"),
        s => (s, "Sekunde", "Sekunden"),
    };
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Restzeit als `0:59` oder `2:00:00`, auf ganze Sekunden aufgerundet.
pub fn countdown(left: Duration) -> String {
    let secs = left.as_millis().div_ceil(1000);
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Was vor dem Entsperren falsch eingegeben wurde, z. B. „3 falsche PINs, 1 falsches Master-Passwort“.
pub fn wrong_inputs(pins: u32, masters: u32) -> Option<String> {
    let part = |n: u32, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let parts: Vec<String> = [
        part(pins, "falsche PIN", "falsche PINs"),
        part(masters, "falsches Master-Passwort", "falsche Master-Passwörter"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);
    const SECOND: Duration = Duration::from_secs(1);

    fn fail_times(guard: &mut PinGuard, n: u32, now: Instant) -> PinFailure {
        (0..n).map(|_| guard.fail(now)).last().unwrap()
    }

    #[test]
    fn five_wrong_pins_mean_sixty_seconds() {
        let now = Instant::now();
        let mut g = PinGuard::default();
        assert_eq!(g.fail(now), PinFailure::Retry { left: 4, then: Some(MINUTE) });
        assert_eq!(fail_times(&mut g, 3, now), PinFailure::Retry { left: 1, then: Some(MINUTE) });
        assert_eq!(g.waiting(now), None);
        assert_eq!(g.fail(now), PinFailure::Wait(MINUTE));
        assert_eq!(g.waiting(now), Some(MINUTE));
        assert_eq!(g.waiting(now + 59 * SECOND), Some(SECOND));
        assert_eq!(g.waiting(now + MINUTE), None);
    }

    #[test]
    fn waits_grow_up_to_one_day_then_pin_is_blocked() {
        let mut now = Instant::now();
        let mut g = PinGuard::default();
        let mut waits = Vec::new();
        while let PinFailure::Wait(d) = fail_times(&mut g, TRIES_PER_STEP, now) {
            waits.push(d.as_secs() / 60);
            now += d;
        }
        assert_eq!(waits, [1, 3, 10, 30, 120, 480, 1440]);
        assert_eq!(g.failures(), 40);
        assert_eq!(g.fail(now), PinFailure::Blocked, "bleibt gesperrt");
    }

    #[test]
    fn last_step_announces_the_block() {
        let now = Instant::now();
        let mut g = PinGuard::default();
        assert_eq!(fail_times(&mut g, 36, now), PinFailure::Retry { left: 4, then: None });
    }

    #[test]
    fn reset_starts_over() {
        let now = Instant::now();
        let mut g = PinGuard::default();
        fail_times(&mut g, 5, now);
        g.reset();
        assert_eq!((g.failures(), g.waiting(now)), (0, None));
        assert_eq!(g.fail(now), PinFailure::Retry { left: 4, then: Some(MINUTE) });
    }

    #[test]
    fn pin_is_valid_for_eight_hours() {
        let (t, c) = (Instant::now(), SystemTime::now());
        let m = MasterEntered::new(t, c);
        assert_eq!(m.pin_valid_for(t + 7 * HOUR, c + 7 * HOUR), Some(HOUR));
        assert_eq!(m.pin_valid_for(t + 8 * HOUR, c + 8 * HOUR), None);
    }

    #[test]
    fn standby_and_clock_changes_do_not_extend_the_pin() {
        let (t, c) = (Instant::now(), SystemTime::now());
        let m = MasterEntered::new(t, c);
        // Im Standby kann `Instant` stehen bleiben, die Uhr läuft weiter.
        assert_eq!(m.pin_valid_for(t + MINUTE, c + 9 * HOUR), None);
        // Zurückgestellte Uhr: `Instant` zählt trotzdem.
        assert_eq!(m.pin_valid_for(t + 9 * HOUR, c - HOUR), None);
        assert_eq!(m.pin_valid_for(t + HOUR, c - HOUR), Some(7 * HOUR));
    }

    fn temp_vault(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aegis-app-tries-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("vault.aegis")
    }

    /// `n` falsche Master-Passwörter; wartet dazwischen jede Wartezeit ab.
    fn wrong_masters(
        a: &mut MasterAttempts,
        vault: &Path,
        n: u32,
        mut now: Instant,
        mut clock: SystemTime,
    ) -> (Instant, SystemTime) {
        for _ in 0..n {
            let wait = a.waiting(now).unwrap_or_default();
            now += wait;
            clock += wait;
            a.begin(vault, now, clock);
        }
        (now, clock)
    }

    #[test]
    fn master_waits_grow_and_stay_at_one_day() {
        let vault = temp_vault("grow");
        let (mut now, mut clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        let mut waits = Vec::new();
        for _ in 0..9 {
            (now, clock) = wrong_masters(&mut a, &vault, 5, now, clock);
            waits.push(a.waiting(now).unwrap().as_secs() / 60);
        }
        assert_eq!(waits, [1, 3, 10, 30, 120, 480, 1440, 1440, 1440]);
        assert_eq!(a.failure(false), MasterFailure::Wait(Duration::from_secs(86_400)));
    }

    #[test]
    fn master_failure_counts_down_to_the_wait() {
        let vault = temp_vault("countdown");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        a.begin(&vault, now, clock);
        assert_eq!(a.failure(false), MasterFailure::Retry { left: 4, then: Some(MINUTE) });
        wrong_masters(&mut a, &vault, 4, now, clock);
        assert_eq!(a.failure(false), MasterFailure::Wait(MINUTE));
    }

    #[test]
    fn with_deletion_on_the_fifth_failure_destroys() {
        let vault = temp_vault("destroy");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        wrong_masters(&mut a, &vault, 4, now, clock);
        assert_eq!(a.failure(true), MasterFailure::Retry { left: 1, then: None });
        a.begin(&vault, now, clock);
        assert_eq!(a.failure(true), MasterFailure::Destroy);
    }

    #[test]
    fn master_count_and_wait_survive_a_restart() {
        let vault = temp_vault("restart");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        assert_eq!((a.count(), a.waiting(now)), (0, None));
        wrong_masters(&mut a, &vault, 5, now, clock);
        let later = MasterAttempts::load(&vault, now, clock + 20 * SECOND);
        assert_eq!(later.count(), 5);
        // Die Uhrzeit steht in ganzen Sekunden in der Datei.
        let left = later.waiting(now).unwrap();
        assert!(left > 39 * SECOND && left <= 41 * SECOND, "{left:?}");
        assert_eq!(MasterAttempts::load(&vault, now, clock + 2 * MINUTE).waiting(now), None);
    }

    #[test]
    fn a_clock_set_back_never_waits_longer_than_the_step() {
        let vault = temp_vault("clock");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        wrong_masters(&mut a, &vault, 5, now, clock);
        assert_eq!(MasterAttempts::load(&vault, now, clock - 1000 * HOUR).waiting(now), Some(MINUTE));
    }

    #[test]
    fn clearing_removes_the_file() {
        let vault = temp_vault("clear");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        wrong_masters(&mut a, &vault, 5, now, clock);
        assert!(tries_path(&vault).exists());
        a.clear(&vault);
        assert_eq!((a.count(), a.waiting(now)), (0, None));
        assert!(!tries_path(&vault).exists());
    }

    #[test]
    fn cancelled_attempt_does_not_count() {
        let vault = temp_vault("cancel");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        wrong_masters(&mut a, &vault, 5, now, clock);
        a.cancel(&vault);
        assert_eq!((a.count(), a.waiting(now)), (4, None));
        let loaded = MasterAttempts::load(&vault, now, clock);
        assert_eq!((loaded.count(), loaded.waiting(now)), (4, None));
    }

    /// Zwei Aegis-Fenster: Das zweite übernimmt Zähler und Wartezeit des ersten.
    #[test]
    fn refresh_adopts_attempts_of_another_window() {
        let vault = temp_vault("two");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut first = MasterAttempts::load(&vault, now, clock);
        let mut second = MasterAttempts::load(&vault, now, clock);
        wrong_masters(&mut first, &vault, 5, now, clock);
        second.refresh(&vault, now, clock);
        assert_eq!(second.count(), 5);
        assert!(second.waiting(now).is_some());
    }

    /// Sonst könnte ein Fenster den Tresor löschen, obwohl im anderen gerade richtig entsperrt wurde.
    #[test]
    fn unlocking_in_another_window_resets_this_one_too() {
        let vault = temp_vault("two-unlock");
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut first = MasterAttempts::load(&vault, now, clock);
        let mut second = MasterAttempts::load(&vault, now, clock);
        wrong_masters(&mut second, &vault, 4, now, clock);
        first.refresh(&vault, now, clock);
        first.clear(&vault);
        second.refresh(&vault, now, clock);
        second.begin(&vault, now, clock);
        assert_eq!(second.failure(true), MasterFailure::Retry { left: 4, then: None });
    }

    #[test]
    fn keeps_counting_in_memory_when_the_file_cannot_be_written() {
        let vault = temp_vault("readonly");
        fs::create_dir(tries_path(&vault)).unwrap(); // Ordner statt Datei: Schreiben scheitert
        let (now, clock) = (Instant::now(), SystemTime::now());
        let mut a = MasterAttempts::load(&vault, now, clock);
        for n in 1..=5 {
            a.refresh(&vault, now, clock);
            a.begin(&vault, now, clock);
            assert_eq!(a.count(), n);
        }
        a.refresh(&vault, now, clock);
        assert_eq!(a.waiting(now), Some(MINUTE));
    }

    #[test]
    fn durations_are_readable() {
        let texts: Vec<_> = WAITS.iter().map(|&d| duration_text(d)).collect();
        assert_eq!(texts, ["60 Sekunden", "3 Minuten", "10 Minuten", "30 Minuten", "2 Stunden", "8 Stunden", "1 Tag"]);
    }

    #[test]
    fn countdown_rounds_up() {
        assert_eq!(countdown(Duration::from_millis(58_200)), "0:59");
        assert_eq!(countdown(MINUTE), "1:00");
        assert_eq!(countdown(2 * HOUR + 5 * SECOND), "2:00:05");
    }

    #[test]
    fn notice_names_what_was_wrong() {
        assert_eq!(wrong_inputs(0, 0), None);
        assert_eq!(wrong_inputs(1, 0).unwrap(), "1 falsche PIN");
        assert_eq!(wrong_inputs(0, 1).unwrap(), "1 falsches Master-Passwort");
        assert_eq!(wrong_inputs(3, 2).unwrap(), "3 falsche PINs, 2 falsche Master-Passwörter");
    }
}
