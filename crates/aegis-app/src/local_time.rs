//! Zeitpunkte in der Zeitzone des PCs, z. B. „22.12.2026, 16:05 Uhr“.

use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

/// 100-ns-Schritte zwischen 1601 (Windows) und 1970 (Unix).
const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// `None`, wenn Windows den Zeitpunkt nicht darstellen kann.
pub fn local(unix_seconds: u64) -> Option<String> {
    let ticks = unix_seconds.checked_mul(10_000_000)?.checked_add(UNIX_EPOCH_TICKS)?;
    let file_time = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let empty =
        SYSTEMTIME { wYear: 0, wMonth: 0, wDayOfWeek: 0, wDay: 0, wHour: 0, wMinute: 0, wSecond: 0, wMilliseconds: 0 };
    let (mut utc, mut local) = (empty, empty);
    // SAFETY: Alle Zeiger zeigen auf gültige lokale Werte; null steht laut Windows für die eingestellte Zeitzone.
    let ok = unsafe {
        FileTimeToSystemTime(&file_time, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0
    };
    ok.then(|| {
        format!("{:02}.{:02}.{}, {:02}:{:02} Uhr", local.wDay, local.wMonth, local.wYear, local.wHour, local.wMinute)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_a_known_time() {
        // 15.06.2026, 12:00 UTC: In jeder Zeitzone derselbe Monat.
        let text = local(1_781_524_800).unwrap();
        assert!(text.contains(".06.2026, ") && text.ends_with(" Uhr"), "{text}");
        assert_eq!(text.len(), "15.06.2026, 12:00 Uhr".len());
    }

    #[test]
    fn impossible_times_are_none() {
        assert_eq!(local(u64::MAX), None);
        assert_eq!(local(u64::MAX / 10_000_000), None);
    }
}
