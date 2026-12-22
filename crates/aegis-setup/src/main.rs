//! `aegis-vX.Y.Z-setup.exe`: installiert Aegis pro Benutzer und deinstalliert es wieder.
//!
//! Aufrufe:
//! - ohne Argumente: Installations-Assistent
//! - `--uninstall`: von Windows („Apps“) aus `uninstall.exe` im Programmordner gestartet; kopiert
//!   sich nach `%TEMP%` und startet dort neu, weil eine laufende .exe sich nicht selbst löschen kann
//! - `--uninstall-from <Ordner>`: der eigentliche Deinstallations-Assistent
#![windows_subsystem = "windows"]

mod install;
mod payload;
// Dasselbe Farbschema, dieselben Schriften und Bausteine wie die App.
#[allow(dead_code)]
#[path = "../../aegis-app/src/theme.rs"]
mod theme;
mod wizard;

use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

use eframe::egui;
use wizard::{Mode, Wizard};

#[derive(Debug, PartialEq)]
enum Launch {
    Install,
    /// Aus dem Programmordner gestartet: erst nach %TEMP% umziehen.
    RelaunchForUninstall,
    Uninstall {
        dir: PathBuf,
    },
}

fn parse_args(args: &[String]) -> Launch {
    match args {
        [flag] if flag == "--uninstall" => Launch::RelaunchForUninstall,
        [flag, dir] if flag == "--uninstall-from" => Launch::Uninstall { dir: PathBuf::from(dir) },
        _ => Launch::Install,
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = match parse_args(&args) {
        Launch::Install => Mode::Install,
        Launch::Uninstall { dir } => Mode::Uninstall { dir },
        Launch::RelaunchForUninstall => match relaunch_from_temp() {
            Ok(()) => return Ok(()),
            // Ohne Kopie trotzdem anbieten; dann bleibt höchstens uninstall.exe liegen.
            Err(dir) => Mode::Uninstall { dir },
        },
    };
    let temp_copy = matches!(mode, Mode::Uninstall { .. }).then(own_temp_copy).flatten();
    let payload = match mode {
        Mode::Install => payload::embedded(),
        Mode::Uninstall { .. } => Err(String::new()),
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if matches!(mode, Mode::Install) { "Aegis Setup" } else { "Aegis deinstallieren" })
            // 520 hoch: Platz für die längste Seite (Deinstallation mit Warnung) ohne Abschneiden.
            .with_inner_size([760.0, 520.0])
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../../aegis-app/assets/icon/aegis-256.png"))
                    .expect("gültiges PNG"),
            ),
        // Wie in der App: sonst werden die Ecken außerhalb der Rundung sichtbar.
        dithering: false,
        ..Default::default()
    };
    let result = eframe::run_native(
        "Aegis Setup",
        options,
        Box::new(|cc| {
            theme::install_fonts(&cc.egui_ctx);
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(Wizard::new(mode, payload)))
        }),
    );
    if let Some(copy) = temp_copy {
        delete_after_exit(&copy);
    }
    result
}

/// Kopiert sich nach %TEMP% und startet die Kopie mit `--uninstall-from <Programmordner>`.
/// Gibt bei einem Fehler den Programmordner zurück, um direkt hier weiterzumachen.
fn relaunch_from_temp() -> Result<(), PathBuf> {
    let exe = std::env::current_exe().map_err(|_| PathBuf::new())?;
    let dir = exe.parent().map(PathBuf::from).unwrap_or_default();
    let copy = std::env::temp_dir().join(format!("aegis-uninstall-{}.exe", std::process::id()));
    std::fs::copy(&exe, &copy).map_err(|_| dir.clone())?;
    Command::new(&copy).arg("--uninstall-from").arg(&dir).spawn().map(|_| ()).map_err(|_| dir)
}

/// Diese .exe, wenn sie eine Kopie in %TEMP% ist (nur die darf sich nach dem Ende löschen).
fn own_temp_copy() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let in_temp = exe.parent()? == std::env::temp_dir().as_path();
    let name_ok = exe.file_name()?.to_string_lossy().starts_with("aegis-uninstall-");
    (in_temp && name_ok).then_some(exe)
}

/// Löscht die Temp-Kopie kurz nach dem Beenden (eine laufende .exe kann sich nicht selbst löschen).
///
/// Feste Pfade nach System32: Ohne sie würde zuerst im Ordner dieser .exe gesucht, also in %TEMP%,
/// und eine dort abgelegte fremde `cmd.exe` gestartet. Der Dateiname kommt über eine Variable, damit
/// Zeichen wie `&` in einem Benutzernamen nicht als Befehl gelten.
#[cfg(windows)]
fn delete_after_exit(exe: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    const SYSTEM32: &str = r"C:\Windows\System32";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = Command::new(format!(r"{SYSTEM32}\cmd.exe"))
        .raw_arg(format!(
            r#"/d /v:off /s /c "{SYSTEM32}\ping.exe 127.0.0.1 -n 3 >nul & del /f /q "%AEGIS_TEMP_COPY%"""#
        ))
        .env("AEGIS_TEMP_COPY", exe)
        .current_dir(SYSTEM32)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(not(windows))]
fn delete_after_exit(_exe: &std::path::Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn arguments() {
        assert_eq!(parse_args(&args(&[])), Launch::Install);
        assert_eq!(parse_args(&args(&["--uninstall"])), Launch::RelaunchForUninstall);
        assert_eq!(
            parse_args(&args(&["--uninstall-from", r"C:\Aegis"])),
            Launch::Uninstall { dir: PathBuf::from(r"C:\Aegis") }
        );
        assert_eq!(parse_args(&args(&["--irgendwas"])), Launch::Install);
    }

    #[cfg(windows)]
    #[test]
    fn temp_copy_with_special_characters_is_deleted() {
        let dir = std::env::temp_dir().join(format!("aegis-setup-self-delete & ein Test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let copy = dir.join("aegis-uninstall-1.exe");
        let other = dir.join("bleibt.txt");
        std::fs::write(&copy, b"x").unwrap();
        std::fs::write(&other, b"x").unwrap();
        delete_after_exit(&copy);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while copy.exists() {
            assert!(std::time::Instant::now() < deadline, "Kopie wurde nicht gelöscht");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(other.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
