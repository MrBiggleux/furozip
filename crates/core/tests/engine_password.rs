//! Passwords: always written to 7zz's stdin, never passed as an argument.
//!
//! Rules established here (7-Zip 26.06):
//! - creation (`a`): `-p` with no value prompts once on stdin, no confirmation;
//! - reading (`l`, `t`, `x`): do NOT pass `-p` at all, 7zz prompts on stdin when it
//!   needs a password. A bare `-p` there means "empty password" and never prompts.

mod common;

use common::{Input, Run, Sandbox, run};

/// 7z passwords may be any Unicode (UTF-16 inside the format).
const PASSWORD: &str = "correct horse ⚡ battery été";
/// ZIP passwords must be ASCII with 7zz on Unix (see `zip_rejects_non_ascii_passwords`).
const ZIP_PASSWORD: &str = "correct horse battery";
/// A name that must never leak before the password is given.
const HIDDEN_NAME: &str = "TOP-SECRET-NAME";

fn source(sb: &Sandbox) {
    let src = sb.root.join("src");
    std::fs::create_dir_all(src.join("dir")).unwrap();
    std::fs::write(src.join(format!("{HIDDEN_NAME}.txt")), b"hidden content").unwrap();
    std::fs::write(src.join("dir/été.txt"), b"accent").unwrap();
}

/// Creates `name` from `src/`, password on stdin. Returns the creation run.
fn create(sb: &Sandbox, name: &str, extra: &[&str]) -> Run {
    source(sb);
    let mut args = vec!["a", "-bsp0", "-p"];
    args.extend_from_slice(extra);
    args.extend_from_slice(&[name, "src"]);
    run(&sb.root, args, Input::Password(password_for(name))).assert_code(0)
}

fn password_for(archive: &str) -> &'static str {
    if archive.ends_with(".zip") {
        ZIP_PASSWORD
    } else {
        PASSWORD
    }
}

#[track_caller]
fn assert_single_prompt(created: &Run) {
    let all = created.all();
    assert_eq!(all.matches("Enter password").count(), 1, "{all}");
    assert!(
        !all.contains("Verify") && !all.contains("Reenter"),
        "no confirmation expected: {all}"
    );
}

// ---------------------------------------------------------------- 7z, hidden names

#[test]
fn create_7z_with_hidden_names_reads_stdin_once() {
    let sb = Sandbox::new();
    assert_single_prompt(&create(&sb, "x.7z", &["-mhe=on"]));
    // the password must not appear in what 7zz echoes back
    assert!(
        !create(&Sandbox::new(), "y.7z", &["-mhe=on"])
            .all()
            .contains(PASSWORD)
    );
}

#[test]
fn hidden_names_list_with_closed_stdin_is_255_and_leaks_nothing() {
    let sb = Sandbox::new();
    create(&sb, "x.7z", &["-mhe=on"]);
    let listing = run(&sb.root, ["l", "-slt", "x.7z"], Input::Closed).assert_code(255);
    let all = listing.all();
    assert!(all.contains("Enter password"), "{all}");
    assert!(all.contains("Break signaled"), "{all}");
    assert!(
        !all.contains(HIDDEN_NAME) && !all.contains("été"),
        "names leaked: {all}"
    );
}

#[test]
fn hidden_names_wrong_password_is_2_with_ambiguous_message() {
    let sb = Sandbox::new();
    create(&sb, "x.7z", &["-mhe=on"]);
    let listing = run(&sb.root, ["l", "-slt", "x.7z"], Input::Password("wrong")).assert_code(2);
    let err = listing.err();
    assert!(
        err.contains("Cannot open encrypted archive. Wrong password?"),
        "{err}"
    );
    assert!(!listing.all().contains(HIDDEN_NAME));
}

#[test]
fn hidden_names_retry_with_right_password_lists() {
    let sb = Sandbox::new();
    create(&sb, "x.7z", &["-mhe=on"]);
    run(&sb.root, ["l", "x.7z"], Input::Password("wrong")).assert_code(2);
    let listing = run(&sb.root, ["l", "-slt", "x.7z"], Input::Password(PASSWORD)).assert_code(0);
    assert!(
        listing
            .out()
            .contains(&format!("Path = src/{HIDDEN_NAME}.txt"))
    );
    assert!(listing.slt("Encrypted").contains(&"+".to_owned()));
}

#[test]
fn bare_p_on_read_means_empty_password() {
    let sb = Sandbox::new();
    create(&sb, "x.7z", &["-mhe=on"]);
    // Linux 23.01 notes said "-p without value reads stdin": not true for reading in 26.06.
    let listing = run(&sb.root, ["l", "-p", "x.7z"], Input::Password(PASSWORD)).assert_code(2);
    assert!(
        !listing.all().contains("Enter password"),
        "{}",
        listing.all()
    );
}

/// Flips one byte of `x.7z` and lists it with the right password.
fn list_damaged(sb: &Sandbox, at: impl Fn(&[u8]) -> usize) -> Run {
    let path = sb.root.join("x.7z");
    let mut bytes = std::fs::read(&path).unwrap();
    let at = at(&bytes);
    bytes[at] ^= 0xff;
    std::fs::write(sb.root.join("damaged.7z"), bytes).unwrap();
    run(&sb.root, ["l", "damaged.7z"], Input::Password(PASSWORD))
}

/// Offset of the 7z "next header" (start header bytes 12..20, relative to byte 32).
fn next_header(bytes: &[u8]) -> usize {
    32 + u64::from_le_bytes(bytes[12..20].try_into().unwrap()) as usize
}

#[test]
fn hidden_names_damage_in_encrypted_header_looks_like_a_wrong_password() {
    let sb = Sandbox::new();
    create(&sb, "x.7z", &["-mhe=on"]);
    // the encrypted header stream sits right before the next-header descriptor
    let listing = list_damaged(&sb, |b| next_header(b) - 4).assert_code(2);
    // Indistinguishable from a wrong password: hence the single UI message
    // « Mot de passe incorrect ou archive abîmée ».
    assert!(
        listing
            .err()
            .contains("Cannot open encrypted archive. Wrong password?"),
        "{}",
        listing.err()
    );
}

#[test]
fn hidden_names_damage_in_header_descriptor_is_unreadable() {
    let sb = Sandbox::new();
    create(&sb, "x.7z", &["-mhe=on"]);
    let listing = list_damaged(&sb, |b| b.len() - 5).assert_code(2);
    let all = listing.all();
    assert!(
        all.contains("Cannot open the file as [7z] archive") && all.contains("Headers Error"),
        "{all}"
    );
    assert!(!all.contains("Wrong password"));
}

// ---------------------------------------------------------------- 7z, visible names

#[test]
fn visible_names_encrypted_content_lists_without_password() {
    let sb = Sandbox::new();
    assert_single_prompt(&create(&sb, "x.7z", &[]));
    let listing = run(&sb.root, ["l", "-slt", "x.7z"], Input::Closed).assert_code(0);
    assert!(listing.out().contains(HIDDEN_NAME));
    assert!(listing.slt("Encrypted").contains(&"+".to_owned()));
    assert!(listing.slt("Method").iter().any(|m| m.contains("7zAES")));
}

#[test]
fn visible_names_test_and_extract() {
    let sb = Sandbox::new();
    create(&sb, "x.7z", &[]);
    run(&sb.root, ["t", "x.7z"], Input::Closed).assert_code(255);
    let wrong = run(&sb.root, ["t", "x.7z"], Input::Password("wrong")).assert_code(2);
    // Which one depends on the archive's random IV: a wrong key yields garbage
    // that LZMA either rejects (Data Error) or decodes to the wrong bytes (CRC
    // Failed). Both name the password, which is what diagnose() looks for.
    let err = wrong.err();
    assert!(
        err.contains("Data Error in encrypted file. Wrong password?")
            || err.contains("CRC Failed in encrypted file. Wrong password?"),
        "{err}"
    );
    run(&sb.root, ["t", "x.7z"], Input::Password(PASSWORD)).assert_code(0);

    let dest = format!("-o{}", sb.dest().display());
    run(
        &sb.root,
        ["x", "-bsp0", &dest, "x.7z"],
        Input::Password(PASSWORD),
    )
    .assert_code(0);
    let extracted = std::fs::read(sb.dest().join(format!("src/{HIDDEN_NAME}.txt"))).unwrap();
    assert_eq!(extracted, b"hidden content");
}

// ---------------------------------------------------------------- ZIP

#[test]
fn zip_defaults_to_zipcrypto_via_stdin() {
    let sb = Sandbox::new();
    assert_single_prompt(&create(&sb, "x.zip", &[]));
    let listing = run(&sb.root, ["l", "-slt", "x.zip"], Input::Closed).assert_code(0);
    // names always visible in ZIP
    assert!(listing.out().contains(HIDDEN_NAME));
    let methods = listing.slt("Method");
    assert!(
        methods.iter().any(|m| m.starts_with("ZipCrypto")),
        "{methods:?}"
    );
}

#[test]
fn zip_aes256_with_mem_switch() {
    let sb = Sandbox::new();
    assert_single_prompt(&create(&sb, "x.zip", &["-mem=AES256"]));
    let listing = run(&sb.root, ["l", "-slt", "x.zip"], Input::Closed).assert_code(0);
    let methods = listing.slt("Method");
    assert!(
        methods.iter().any(|m| m.starts_with("AES-256")),
        "{methods:?}"
    );
    assert!(!methods.iter().any(|m| m.contains("ZipCrypto")));
}

#[test]
fn zip_test_reads_password_from_stdin() {
    for extra in [&[][..], &["-mem=AES256"][..]] {
        let sb = Sandbox::new();
        create(&sb, "x.zip", extra);
        run(&sb.root, ["t", "x.zip"], Input::Closed).assert_code(255);
        let wrong = run(&sb.root, ["t", "x.zip"], Input::Password("wrong")).assert_code(2);
        assert!(wrong.err().contains("Wrong password"), "{}", wrong.err());
        run(&sb.root, ["t", "x.zip"], Input::Password(ZIP_PASSWORD)).assert_code(0);
    }
}

#[test]
fn hide_names_switch_is_rejected_for_zip() {
    let sb = Sandbox::new();
    source(&sb);
    let created = run(
        &sb.root,
        ["a", "-bsp0", "-p", "-mhe=on", "x.zip", "src"],
        Input::Password(ZIP_PASSWORD),
    );
    println!("zip -mhe=on: exit {}\n{}", created.code, created.err());
    assert_ne!(
        created.code, 0,
        "ZIP cannot hide names: the UI must not offer it"
    );
}

#[test]
fn zip_rejects_non_ascii_passwords() {
    // 7zz on Unix cannot encode a non-ASCII ZIP password (ZipCrypto and AES alike):
    // Furozip limits ZIP passwords to printable ASCII and says why.
    for (password, method) in [
        ("café", None),
        ("pass⚡", Some("-mem=AES256")),
        ("日本", None),
    ] {
        let sb = Sandbox::new();
        source(&sb);
        let mut args = vec!["a", "-bsp0", "-p"];
        args.extend(method);
        args.extend(["x.zip", "src"]);
        let created = run(&sb.root, args, Input::Password(password)).assert_code(2);
        assert!(
            created.err().contains("E_INVALIDARG"),
            "{password}: {}",
            created.err()
        );
    }
}

// ---------------------------------------------------------------- damaged / not archives

#[test]
fn unreadable_inputs_are_distinguishable_from_password_errors() {
    let sb = Sandbox::new();
    source(&sb);
    run(&sb.root, ["a", "-bsp0", "plain.7z", "src"], Input::Closed).assert_code(0);
    let bytes = std::fs::read(sb.root.join("plain.7z")).unwrap();
    std::fs::write(sb.root.join("truncated.7z"), &bytes[..100]).unwrap();
    std::fs::write(sb.root.join("noise.bin"), common::noise(4096, 7)).unwrap();

    for (file, needle) in [
        ("truncated.7z", "Cannot open the file as [7z] archive"),
        ("noise.bin", "Cannot open the file as archive"),
    ] {
        let listing = run(&sb.root, ["l", file], Input::Closed).assert_code(2);
        assert!(listing.all().contains(needle), "{file}: {}", listing.all());
        assert!(!listing.all().contains("Wrong password"));
    }
}
