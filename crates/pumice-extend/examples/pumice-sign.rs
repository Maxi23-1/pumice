//! Keys and signatures for plugin authors and for the community index. The format is the one of
//! `minisign`, so its command line tool works just as well.
//!
//! ```text
//! cargo run -p pumice-extend --example pumice-sign -- keygen my.key
//! cargo run -p pumice-extend --example pumice-sign -- sign my.key goals.pumiceplugin
//! cargo run -p pumice-extend --example pumice-sign -- verify <public key> goals.pumiceplugin
//! ```
//!
//! `sign` writes `<file>.minisig` and prints the hash that the index needs. Key files are not
//! encrypted: keep them out of the repository, or make an encrypted one with `minisign -G`.

use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey, SecretKeyBox};
use std::error::Error;
use std::fs;
use std::io::{Cursor, Write};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut out = std::io::stdout();
    match args.as_slice() {
        ["keygen", file] => {
            // Ed25519 on purpose: the default of the crate needs a newer minisign everywhere.
            let k = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)?;
            let mut f = fs::OpenOptions::new().write(true).create_new(true).open(file)?;
            f.write_all(k.sk.to_box(None)?.into_string().as_bytes())?;
            writeln!(out, "public key: {}", k.pk.to_base64())?;
        }
        ["sign", key, file] => {
            let sk = SecretKey::from_unencrypted_box(SecretKeyBox::from_string(&fs::read_to_string(key)?)?)?;
            let data = fs::read(file)?;
            let pk = PublicKey::from_secret_key(&sk)?;
            let name = std::path::Path::new(file).file_name().unwrap_or_default().to_string_lossy();
            let sig = minisign::sign(Some(&pk), &sk, Cursor::new(&data), Some(&format!("file:{name}")), None)?;
            fs::write(format!("{file}.minisig"), sig.into_string())?;
            writeln!(out, "sha256: {}\npublic key: {}", pumice_extend::package::sha256(&data), pk.to_base64())?;
        }
        ["verify", key, file] => {
            pumice_extend::index::verify(&fs::read(file)?, &fs::read_to_string(format!("{file}.minisig"))?, key)?;
            writeln!(out, "the signature is valid")?;
        }
        _ => return Err("usage: pumice-sign keygen <key file> | sign <key file> <file> | verify <public key> <file>".into()),
    }
    Ok(())
}
