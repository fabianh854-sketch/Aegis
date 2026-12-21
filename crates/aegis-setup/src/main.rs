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
    Uninstall { dir: PathBuf },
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
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../../aegis-app/assets/icon/aegis-256.png")).expect("gültiges PNG")),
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
    Command::new(&copy)
        .arg("--uninstall-from")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|_| dir)
}

/// Diese .exe, wenn sie eine Kopie in %TEMP% ist (nur die darf sich nach dem Ende löschen).
fn own_temp_copy() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let in_temp = exe.parent()? == std::env::temp_dir().as_path();
    let name_ok = exe.file_name()?.to_string_lossy().starts_with("aegis-uninstall-");
    (in_temp && name_ok).then_some(exe)
}

/// Löscht die Temp-Kopie kurz nach dem Beenden (eine laufende .exe kann sich nicht selbst löschen).
fn delete_after_exit(exe: &std::path::Path) {
    let mut command = Command::new("cmd");
    command
        .args(["/d", "/c", "ping", "127.0.0.1", "-n", "3", ">", "nul", "&", "del", "/f", "/q"])
        .arg(exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = command.spawn();
}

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
}
