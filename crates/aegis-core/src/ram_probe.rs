//! Nur für den Durchlauf auf echtem Windows, nie mergen: legt je nach VARIANTE einen Schritt mit einer frischen
//! Nummer ein, verwirft alles und wartet. e2e/ram.py durchsucht dann diesen Prozess.
use std::io::{Read, Write};
use crate::{crypto, extra_key::ExtraKey, key_store::{self, KeyState, Stored}, storage::tests::temp_dir, user_protect::{self, Purpose}};
#[global_allocator]
static ALLOC: crate::ZeroizingAlloc = crate::ZeroizingAlloc(std::alloc::System);

#[test]
#[ignore]
fn wait_for_scan() {
    let variant = std::env::var("VARIANTE").unwrap();
    let path = temp_dir("ram").join("vault-key.dat");
    let key = ExtraKey::random().unwrap();
    let shown: String = key.number().iter().map(|b| format!("{:02x}", b ^ 0x5A)).collect();
    let kept = match variant.as_str() {
        "nichts" => None,
        "code" => { let code = key.code().unwrap(); assert!(ExtraKey::from_code(&code).unwrap().same(&key)); None }
        "ableiten" => { crypto::derive_key(b"Probe", Some(key.number()), &[7; 16], &crypto::KdfParams { m_cost: 1024, t_cost: 1, p_cost: 1 }).unwrap(); None }
        "alt-speichern" => { user_protect::protect(key.number(), Purpose::ExtraKey).unwrap(); None }
        "alt-lesen" => { let p = user_protect::protect(key.number(), Purpose::ExtraKey).unwrap(); for _ in 0..4 { user_protect::unprotect(&p, Purpose::ExtraKey).unwrap(); } None }
        "neu" => { for _ in 0..3 { key_store::save(&path, &[Stored::new(&key, KeyState::Active)]).unwrap(); assert_eq!(key_store::load(&path).len(), 1); } None }
        "gegenprobe" => Some(key.clone()),
        other => panic!("{other}"),
    };
    drop(key);
    println!("\nNUMMER {shown}");
    std::io::stdout().flush().unwrap();
    let _ = std::io::stdin().read(&mut [0u8; 1]);
    drop(kept);
}
