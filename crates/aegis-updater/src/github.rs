//! Releases von GitHub holen und die signierten Manifeste prüfen.

use std::collections::HashMap;

use aegis_update::{
    decide, verify, verify_key_change, Decision, KeyChange, KeySet, Manifest, UpdateError, Version, KEY_CHANGE_NAME,
    KEY_CHANGE_SIGNATURE_NAME, MANIFEST_NAME, SIGNATURE_NAME,
};
use serde::Deserialize;

use crate::fetch::{Fetch, Size};

/// Einzige Quelle der Release-Liste.
pub const RELEASES_URL: &str = "https://api.github.com/repos/fabianh854-sketch/Aegis/releases";
/// Einzige erlaubte Herkunft von Release-Dateien.
pub const DOWNLOAD_PREFIX: &str = "https://github.com/fabianh854-sketch/Aegis/releases/download/";

/// Ein veröffentlichtes Release: Tag-Version und erlaubte Download-URLs je Dateiname.
#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseRef {
    pub tag: Version,
    /// Dateiname → `browser_download_url`
    pub assets: HashMap<String, String>,
}

/// Prüft, ob eine URL von der festen Release-Herkunft stammt.
pub fn is_allowed_url(url: &str) -> bool {
    url.starts_with(DOWNLOAD_PREFIX) && !url.contains("..") && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Höchstens so viele Releases (die neuesten über der installierten Version) werden geprüft.
const MAX_CANDIDATES: usize = 5;

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// Liest die Antwort von `/releases`. Entwürfe, Vorabversionen und Tags, die keine
/// Version sind, fallen weg; Dateien nur mit URL von der festen Release-Herkunft.
pub fn parse_releases(json: &[u8]) -> Result<Vec<ReleaseRef>, UpdateError> {
    // Den Fehlertext von serde_json nicht übernehmen: Er zitiert Werte aus der unsignierten Liste,
    // und die Meldung erscheint in der Oberfläche.
    let releases: Vec<ApiRelease> = serde_json::from_slice(json)
        .map_err(|_| UpdateError::BadFormat("Release-Liste von GitHub nicht lesbar".into()))?;
    Ok(releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let tag = r.tag_name.parse::<Version>().ok()?;
            let assets = r
                .assets
                .into_iter()
                .filter(|a| is_allowed_url(&a.browser_download_url))
                .map(|a| (a.name, a.browser_download_url))
                .collect();
            Some(ReleaseRef { tag, assets })
        })
        .collect())
}

/// Lädt Manifest und Signatur eines Releases und prüft sie.
/// Außen: Netzfehler (Prüfung abbrechen); innen: Ergebnis der Prüfung für [`decide`].
fn load_manifest(
    fetch: &dyn Fetch,
    release: &ReleaseRef,
    keys: &[&str],
    now: u64,
) -> Result<Result<Manifest, UpdateError>, UpdateError> {
    let (Some(manifest_url), Some(sig_url)) = (release.assets.get(MANIFEST_NAME), release.assets.get(SIGNATURE_NAME))
    else {
        return Ok(Err(UpdateError::BadFormat("Manifest oder Signatur fehlt im Release".into())));
    };
    let json = fetch.get(manifest_url, Size::Small)?;
    let sig = fetch.get(sig_url, Size::Small)?;
    let Ok(sig) = String::from_utf8(sig) else {
        return Ok(Err(UpdateError::BadSignature));
    };
    Ok(verify(&json, &sig, keys, now))
}

/// Lädt den Schlüsselwechsel eines Releases, falls einer beiliegt.
///
/// Ein ungültiger wird übergangen, als läge er nicht bei: Wer ihn fälschen kann, könnte ihn auch
/// weglassen, und nach einem Austausch des Notfallschlüssels können ältere Versionen neuere Wechsel
/// nicht mehr prüfen, ihrem Hauptschlüssel aber womöglich noch trauen.
fn load_key_change(
    fetch: &dyn Fetch,
    release: &ReleaseRef,
    recovery: &[&str],
) -> Result<Option<KeyChange>, UpdateError> {
    let (Some(url), Some(sig_url)) =
        (release.assets.get(KEY_CHANGE_NAME), release.assets.get(KEY_CHANGE_SIGNATURE_NAME))
    else {
        return Ok(None);
    };
    let json = fetch.get(url, Size::Small)?;
    let sig = fetch.get(sig_url, Size::Small)?;
    Ok(String::from_utf8(sig).ok().and_then(|sig| verify_key_change(&json, &sig, recovery)))
}

/// Ergebnis der Prüfung mit dem, was eine Installation dazu braucht.
#[derive(Debug)]
pub struct Checked {
    pub decision: Decision,
    /// Die betrachteten Releases, das höchste zuerst.
    pub releases: Vec<ReleaseRef>,
    /// Hauptschlüssel, die nach den gefundenen Schlüsselwechseln gelten.
    pub keys: Vec<String>,
}

/// Holt Releases und Manifeste und entscheidet über ein Update-Angebot.
///
/// Zuerst werden die Schlüsselwechsel aller betrachteten Releases gesammelt, dann gilt für alle
/// Manifeste derselbe Hauptschlüssel. Ein gesperrter Schlüssel zählt also auch bei Releases nicht
/// mehr, denen kein Wechsel beiliegt.
///
/// Geprüft werden Releases über `installed`, absteigend nach Tag-Version, höchstens
/// [`MAX_CANDIDATES`]. Gibt es keine, wird das höchste übrige Release geprüft: Sein Manifest muss
/// bestätigen, dass es nichts Neueres gibt.
pub fn check_releases(fetch: &dyn Fetch, installed: Version, keys: &KeySet, now: u64) -> Result<Checked, UpdateError> {
    let json = fetch.get(RELEASES_URL, Size::Small)?;
    let mut releases = parse_releases(&json)?;
    releases.sort_by_key(|r| std::cmp::Reverse(r.tag));
    let newer = releases.iter().filter(|r| r.tag > installed).count();
    releases.truncate(newer.clamp(1, MAX_CANDIDATES));

    let mut changes = Vec::new();
    for release in &releases {
        changes.extend(load_key_change(fetch, release, keys.recovery)?);
    }
    let keys = keys.effective(changes);
    let main: Vec<&str> = keys.iter().map(String::as_str).collect();

    let mut candidates = Vec::with_capacity(releases.len());
    for release in &releases {
        candidates.push((release.tag, load_manifest(fetch, release, &main, now)?));
    }
    Ok(Checked { decision: decide(installed, candidates, now), releases, keys })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::*;
    use serde_json::json;

    /// Nur die Entscheidung.
    fn check(fetch: &dyn Fetch, installed: Version, keys: &KeySet, now: u64) -> Result<Decision, UpdateError> {
        check_releases(fetch, installed, keys, now).map(|checked| checked.decision)
    }

    /// Nur Hauptschlüssel, kein Notfallschlüssel.
    fn main_only<'a>(main: &'a [&'a str]) -> KeySet<'a> {
        KeySet { main, serial: 0, recovery: &[] }
    }

    #[test]
    fn parse_releases_skips_drafts_prereleases_and_foreign_urls() {
        let good = asset_url("v0.2.0", "aegis.exe");
        let json = serde_json::to_vec(&json!([
            release_entry(
                "v0.2.0",
                false,
                false,
                &[
                    ("aegis.exe", good.clone()),
                    ("evil.exe", "https://evil.example/aegis.exe".into()),
                    ("http.exe", good.replace("https://", "http://")),
                    ("other.exe", "https://github.com/someone-else/Aegis/releases/download/v0.2.0/x".into()),
                    ("dots.exe", format!("{DOWNLOAD_PREFIX}../../../x")),
                ]
            ),
            release_entry("v0.3.0", true, false, &[("aegis.exe", asset_url("v0.3.0", "aegis.exe"))]),
            release_entry("v0.4.0", false, true, &[("aegis.exe", asset_url("v0.4.0", "aegis.exe"))]),
            release_entry("v0.5.0-beta", false, false, &[]),
            release_entry("nightly", false, false, &[]),
            release_entry("0.1.1", false, false, &[]),
        ]))
        .unwrap();
        let releases = parse_releases(&json).unwrap();
        assert_eq!(releases.len(), 2, "{releases:?}");
        assert_eq!(releases[0].tag, v("0.2.0"));
        assert_eq!(releases[0].assets, HashMap::from([("aegis.exe".to_string(), good)]));
        assert_eq!(releases[1].tag, v("0.1.1"));
        assert!(releases[1].assets.is_empty());
    }

    #[test]
    fn parse_releases_rejects_garbage() {
        assert!(matches!(parse_releases(b"{\"message\":\"rate limit\"}"), Err(UpdateError::BadFormat(_))));
        assert!(matches!(parse_releases(b"<html>"), Err(UpdateError::BadFormat(_))));
    }

    #[test]
    fn check_available_end_to_end_with_fake_fetch() {
        let key = Key::new();
        let mut fetch = FakeFetch::default();
        let entries = vec![
            publish(&mut fetch, &key, "v0.2.0"),
            publish(&mut fetch, &key, "v0.3.0"),
            release_entry("v0.1.0", false, false, &[]),
        ];
        set_releases(&mut fetch, entries);
        let decision = check(&fetch, v("0.1.0"), &main_only(&[&key.public()]), NOW).unwrap();
        match decision {
            Decision::Available { manifest, security } => {
                assert_eq!(manifest, test_manifest("0.3.0"));
                assert!(!security);
            }
            other => panic!("unerwartet: {other:?}"),
        }

        let Checked { releases, .. } = check_releases(&fetch, v("0.1.0"), &main_only(&[&key.public()]), NOW).unwrap();
        assert_eq!(releases[0].tag, v("0.3.0"), "absteigend sortiert");
    }

    #[test]
    fn check_none_when_no_release_newer() {
        let key = Key::new();
        let mut fetch = FakeFetch::default();
        let entries = vec![publish(&mut fetch, &key, "v0.2.0"), release_entry("v0.1.0", false, false, &[])];
        set_releases(&mut fetch, entries);
        assert_eq!(check(&fetch, v("0.2.0"), &main_only(&[&key.public()]), NOW), Ok(Decision::UpToDate));
        // Ohne vertrauenswürdigen Schlüssel ist „nichts Neues“ nicht bestätigt.
        assert_eq!(check(&fetch, v("0.2.0"), &main_only(&[]), NOW), Ok(Decision::Unconfirmed));
    }

    #[test]
    fn check_detects_hidden_release_once_installed_manifest_expires() {
        // v0.3.0 ist erschienen, wurde aber aus der unsignierten Liste entfernt.
        let key = Key::new();
        let mut fetch = FakeFetch::default();
        let entries = vec![publish(&mut fetch, &key, "v0.2.0")];
        set_releases(&mut fetch, entries);
        let expired_at = test_manifest("0.2.0").expires_at;
        assert_eq!(
            check(&fetch, v("0.2.0"), &main_only(&[&key.public()]), expired_at + 1),
            Ok(Decision::Stale { version: v("0.2.0"), expired_at })
        );
    }

    #[test]
    fn check_unconfirmed_when_nothing_is_signed() {
        let key = Key::new();
        let mut fetch = FakeFetch::default();
        for entries in [vec![], vec![release_entry("v0.2.0", false, false, &[])]] {
            set_releases(&mut fetch, entries);
            assert_eq!(check(&fetch, v("0.2.0"), &main_only(&[&key.public()]), NOW), Ok(Decision::Unconfirmed));
        }
    }

    #[test]
    fn check_without_newer_release_fetches_only_the_highest_manifest() {
        let key = Key::new();
        let mut fetch = FakeFetch::default();
        let entries = ["v0.1.0", "v0.3.0", "v0.2.0"].map(|tag| publish(&mut fetch, &key, tag)).to_vec();
        set_releases(&mut fetch, entries);
        let counting = CountingFetch::new(&fetch);
        assert_eq!(check(&counting, v("0.3.0"), &main_only(&[&key.public()]), NOW), Ok(Decision::UpToDate));
        let manifests = counting.requested(MANIFEST_NAME);
        assert_eq!(manifests.len(), 1, "{manifests:?}");
        assert!(manifests[0].contains("v0.3.0"));
    }

    #[test]
    fn parse_error_does_not_quote_the_unsigned_list() {
        // serde_json zitiert unbekannte Werte; der Text landet sonst in der Oberfläche.
        let json = r#"[{"tag_name":"v1.0.0","draft":"Ruf 0900-1234 an","prerelease":false}]"#;
        let text = parse_releases(json.as_bytes()).unwrap_err().to_string();
        assert!(!text.contains("0900"), "{text}");
        assert!(text.contains("Release-Liste"), "{text}");
    }

    #[test]
    fn check_rejected_when_newer_signature_bad() {
        let key = Key::new();
        let attacker = Key::new();
        let mut fetch = FakeFetch::default();
        let entries = vec![publish(&mut fetch, &attacker, "v0.3.0"), release_entry("v0.1.0", false, false, &[])];
        set_releases(&mut fetch, entries);
        assert!(matches!(
            check(&fetch, v("0.1.0"), &main_only(&[&key.public()]), NOW),
            Ok(Decision::Rejected { version, .. }) if version == v("0.3.0")
        ));
        // Leere Schlüsselliste: neueres Release wird ebenfalls abgelehnt.
        assert!(matches!(
            check(&fetch, v("0.1.0"), &main_only(&[]), NOW),
            Ok(Decision::Rejected { version, .. }) if version == v("0.3.0")
        ));
    }

    #[test]
    fn check_rejected_when_newer_release_has_no_manifest() {
        let key = Key::new();
        let mut fetch = FakeFetch::default();
        let entries = vec![release_entry("v0.3.0", false, false, &[("aegis.exe", asset_url("v0.3.0", "aegis.exe"))])];
        set_releases(&mut fetch, entries);
        assert!(matches!(
            check(&fetch, v("0.1.0"), &main_only(&[&key.public()]), NOW),
            Ok(Decision::Rejected { version, .. }) if version == v("0.3.0")
        ));
    }

    #[test]
    fn check_network_error_is_error() {
        let fetch = FakeFetch::default();
        assert!(matches!(check(&fetch, v("0.1.0"), &main_only(&[]), NOW), Err(UpdateError::Network(_))));
    }

    #[test]
    fn check_fetches_at_most_five_newest_manifests() {
        let key = Key::new();
        let mut fetch = FakeFetch::default();
        let mut entries = Vec::new();
        for minor in 2..=8 {
            entries.push(publish(&mut fetch, &key, &format!("v0.{minor}.0")));
        }
        set_releases(&mut fetch, entries);
        let counting = CountingFetch::new(&fetch);
        let decision = check(&counting, v("0.1.0"), &main_only(&[&key.public()]), NOW).unwrap();
        assert!(matches!(
            decision,
            Decision::Available { manifest, .. } if manifest.version == v("0.8.0")
        ));
        let manifests = counting.requested(MANIFEST_NAME);
        assert_eq!(manifests.len(), 5, "{manifests:?}");
        assert!(!manifests.iter().any(|u| u.contains("v0.2.0") || u.contains("v0.3.0")));
    }

    // ---- Schlüsselwechsel im Notfall. Installiert ist v0.4.0 (Nummer 0), v0.5.0 bringt den neuen Schlüssel.

    struct Emergency {
        old: Key,
        new: Key,
        recovery: Key,
        fetch: FakeFetch,
    }

    impl Emergency {
        fn new() -> Self {
            Self { old: Key::new(), new: Key::new(), recovery: Key::new(), fetch: FakeFetch::default() }
        }

        fn check_from(&self, installed: &str, main: &Key, serial: u32, now: u64) -> Decision {
            let (main, recovery) = (main.public(), self.recovery.public());
            let keys = KeySet { main: &[&main], serial, recovery: &[&recovery] };
            check(&self.fetch, v(installed), &keys, now).unwrap()
        }

        /// Release mit neuem Schlüssel samt beiliegendem Wechsel.
        fn publish_changed(&mut self, tag: &str) -> serde_json::Value {
            let mut entry = publish(&mut self.fetch, &self.new, tag);
            attach_key_change(&mut self.fetch, &mut entry, tag, &self.recovery, &KeyChange::new(1, self.new.public()));
            entry
        }
    }

    fn offers(decision: &Decision, version: &str) -> bool {
        matches!(decision, Decision::Available { manifest, .. } if manifest.version == v(version))
    }

    #[test]
    fn lost_key_old_version_accepts_update_with_new_key() {
        let mut e = Emergency::new();
        let entries = vec![e.publish_changed("v0.5.0"), publish(&mut e.fetch, &e.old, "v0.4.0")];
        set_releases(&mut e.fetch, entries);
        assert!(offers(&e.check_from("0.4.0", &e.old, 0, NOW), "0.5.0"));
        // Nach dem Update: neuer Schlüssel eingebaut, alles aktuell.
        assert_eq!(e.check_from("0.5.0", &e.new, 1, NOW), Decision::UpToDate);
    }

    #[test]
    fn late_user_reaches_a_much_later_release_directly() {
        // Der Wechsel selbst ist alt, das Manifest von v0.7.0 frisch: Es zählt nur Letzteres.
        let mut e = Emergency::new();
        let entries = ["v0.7.0", "v0.6.0", "v0.5.0"].map(|tag| e.publish_changed(tag)).to_vec();
        set_releases(&mut e.fetch, entries);
        assert!(offers(&e.check_from("0.4.0", &e.old, 0, NOW), "0.7.0"));
    }

    #[test]
    fn stolen_key_is_rejected_as_soon_as_the_change_is_visible() {
        // Der Dieb veröffentlicht v0.9.0 mit dem gestohlenen Schlüssel, ohne den Wechsel beizulegen.
        let mut e = Emergency::new();
        let evil = publish(&mut e.fetch, &e.old, "v0.9.0");
        set_releases(&mut e.fetch, vec![evil.clone()]);
        assert!(offers(&e.check_from("0.4.0", &e.old, 0, NOW), "0.9.0"), "ohne Wechsel wirkt der Diebstahl");

        let entries = vec![evil, e.publish_changed("v0.5.0")];
        set_releases(&mut e.fetch, entries);
        assert!(offers(&e.check_from("0.4.0", &e.old, 0, NOW), "0.5.0"));
        // Wer schon aktualisiert hat, sieht das Release des Diebs als Manipulation.
        assert!(matches!(
            e.check_from("0.5.0", &e.new, 1, NOW),
            Decision::Rejected { version, .. } if version == v("0.9.0")
        ));
    }

    #[test]
    fn thief_cannot_sign_a_key_change_or_replay_an_old_one() {
        let mut e = Emergency::new();
        let thief = Key::new();
        // Mit dem gestohlenen Hauptschlüssel signierter Wechsel auf den Schlüssel des Diebs.
        let mut entry = publish(&mut e.fetch, &thief, "v0.9.0");
        attach_key_change(&mut e.fetch, &mut entry, "v0.9.0", &e.old, &KeyChange::new(1, thief.public()));
        set_releases(&mut e.fetch, vec![entry]);
        assert!(matches!(e.check_from("0.4.0", &e.old, 0, NOW), Decision::Rejected { .. }));

        // Der Schlüssel Nummer 1 wurde später gestohlen und durch Nummer 2 ersetzt. Der alte, echt
        // signierte Wechsel auf Nummer 1 hilft dem Dieb nicht mehr.
        let entry = e.publish_changed("v0.9.0");
        set_releases(&mut e.fetch, vec![entry]);
        assert!(matches!(e.check_from("0.6.0", &thief, 2, NOW), Decision::Rejected { .. }));
    }

    #[test]
    fn recovery_key_cannot_sign_manifests() {
        let mut e = Emergency::new();
        let entry = publish(&mut e.fetch, &e.recovery, "v0.5.0");
        set_releases(&mut e.fetch, vec![entry]);
        assert!(matches!(e.check_from("0.4.0", &e.old, 0, NOW), Decision::Rejected { .. }));
    }

    #[test]
    fn invalid_key_change_does_not_block_normal_updates() {
        let mut e = Emergency::new();
        let mut entry = publish(&mut e.fetch, &e.old, "v0.5.0");
        attach_key_change(&mut e.fetch, &mut entry, "v0.5.0", &Key::new(), &KeyChange::new(1, e.new.public()));
        set_releases(&mut e.fetch, vec![entry]);
        assert!(offers(&e.check_from("0.4.0", &e.old, 0, NOW), "0.5.0"));
    }

    #[test]
    fn unreachable_key_change_aborts_the_check() {
        // Sonst gälte bei einem Netzfehler wieder der gesperrte Schlüssel.
        let mut e = Emergency::new();
        let entry = e.publish_changed("v0.5.0");
        e.fetch.files.remove(&asset_url("v0.5.0", KEY_CHANGE_NAME));
        set_releases(&mut e.fetch, vec![entry]);
        let (main, recovery) = (e.old.public(), e.recovery.public());
        let keys = KeySet { main: &[&main], serial: 0, recovery: &[&recovery] };
        assert!(matches!(check(&e.fetch, v("0.4.0"), &keys, NOW), Err(UpdateError::Network(_))));
    }
}
