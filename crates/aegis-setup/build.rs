//! Bettet die zu installierenden Dateien und die Windows-Ressourcen ein.
//!
//! `AEGIS_PAYLOAD_DIR` zeigt beim Release-Build (scripts\release.ps1) auf den Ordner mit genau den
//! Dateien, die auch hochgeladen werden: aegis.exe, aegis-updater.exe und das signierte Manifest.
//! Ohne die Variable (Entwicklung, CI) entstehen leere Platzhalter; ein solcher Installer weigert
//! sich zu installieren.

use std::{env, fs, path::PathBuf};

/// Dateien, die der Installer enthält. Die Reihenfolge ist egal, die Namen sind fest.
const PAYLOAD: [&str; 4] = ["aegis.exe", "aegis-updater.exe", "aegis-manifest.json", "aegis-manifest.json.minisig"];

fn main() {
    println!("cargo:rerun-if-changed=aegis-setup.rc");
    println!("cargo:rerun-if-changed=aegis-setup.manifest");
    println!("cargo:rerun-if-env-changed=AEGIS_PAYLOAD_DIR");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR fehlt"));
    match env::var_os("AEGIS_PAYLOAD_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => {
            for name in PAYLOAD {
                let src = PathBuf::from(&dir).join(name);
                println!("cargo:rerun-if-changed={}", src.display());
                fs::copy(&src, out.join(name))
                    .unwrap_or_else(|e| panic!("Nutzdaten {} fehlen: {e}", src.display()));
            }
        }
        None => {
            for name in PAYLOAD {
                fs::write(out.join(name), b"").expect("Platzhalter konnte nicht geschrieben werden");
            }
        }
    }

    // Icon und Manifest (asInvoker) nur beim Bauen für Windows.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("aegis-setup.rc", embed_resource::NONE)
            .manifest_required()
            .expect("Ressourcen konnten nicht eingebettet werden (Ressourcen-Compiler rc.exe fehlt?)");
    }
}
