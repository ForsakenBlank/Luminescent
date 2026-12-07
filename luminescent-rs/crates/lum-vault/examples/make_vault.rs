//! Makes a vault with the Rust code for `tools/check_vault_python.py`, which opens it with the Python app's
//! `vault_store.py`. Writes the vault to `<dir>/vault` and what it should hold to `<dir>/expect.json`.
//!
//! cargo run -p lum-vault --example make_vault -- /tmp/some-empty-folder

use std::fs;
use std::path::PathBuf;

use lum_vault::VaultStore;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(std::env::args().nth(1).ok_or("give an empty folder")?);
    let src = dir.join("src");
    fs::create_dir_all(src.join("notes/deep"))?;
    let binary: Vec<u8> = (0..=255u8).cycle().take(3000).collect();
    fs::write(src.join("hello.txt"), "Hello from the Rust vault.\n")?;
    fs::write(src.join("ünïcode name.txt"), "café ☕\n")?;
    fs::write(src.join("empty.txt"), "")?;
    fs::write(src.join("notes/todo.md"), "- [x] vault in Rust\n")?;
    fs::write(src.join("notes/deep/data.bin"), &binary)?;

    let (password, decoy) = ("correct horse battery staple", "decoy password");
    let mut store = VaultStore::new(dir.join("vault"), dir.join("out"), 1);
    let recovery_key = store.create(password, Some(decoy))?;
    let sources = ["hello.txt", "ünïcode name.txt", "empty.txt", "notes"].map(|n| src.join(n));
    store.add_files(&sources, &[], false, &mut |_| {})?;
    let kept = store.decrypt_file(&[], "hello.txt", false, None)?;
    store.lock();
    assert_eq!(store.unlock(decoy)?, Some(lum_vault::Mode::Decoy));
    store.add_files(&[src.join("hello.txt")], &[], false, &mut |_| {})?;
    store.lock();

    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let expect = json!({
        "password": password,
        "decoy_password": decoy,
        "recovery_key": recovery_key,
        "files": {
            "hello.txt": hex(b"Hello from the Rust vault.\n"),
            "\u{fc}n\u{ef}code name.txt": hex("café ☕\n".as_bytes()),
            "empty.txt": "",
            "notes/todo.md": hex(b"- [x] vault in Rust\n"),
            "notes/deep/data.bin": hex(&binary),
        },
        "decoy_files": {"hello.txt": hex(b"Hello from the Rust vault.\n")},
        "perm": {"hello.txt": kept.to_string_lossy()},
    });
    fs::write(dir.join("expect.json"), serde_json::to_string_pretty(&expect)?)?;
    println!("{}", dir.join("vault").display());
    Ok(())
}
