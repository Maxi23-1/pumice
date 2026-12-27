//! Read-only check against worlds of a real installation:
//! `PUMICE_TEST_SAVES=<folder> cargo test -p pumice-worlds --test real_world -- --ignored --nocapture`

use pumice_worlds::nbt::{NbtFile, find_long, snbt};
use pumice_worlds::region::{self, Region};
use std::path::Path;

#[test]
#[ignore = "needs PUMICE_TEST_SAVES"]
fn real_saves_round_trip() {
    let root = std::env::var("PUMICE_TEST_SAVES").expect("set PUMICE_TEST_SAVES");
    let (mut files, mut chunks, mut bad) = (0, 0, vec![]);
    for e in walkdir::WalkDir::new(Path::new(&root)).into_iter().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.ends_with(".dat") || name.ends_with(".dat_old") || name.ends_with(".nbt") {
            let bytes = std::fs::read(e.path()).unwrap();
            match NbtFile::parse(&bytes) {
                Ok(f) => {
                    let raw = f.to_raw().unwrap();
                    assert_eq!(raw, f.compression.decompress(&bytes).unwrap(), "{name}");
                    // NaN never equals itself, so compare the text.
                    let text = snbt::print(&f.root);
                    match snbt::parse(&text) {
                        Ok(t) => assert_eq!(snbt::print(&t), text, "{name}"),
                        Err(e) => panic!("{name}: {e}"),
                    }
                    files += 1;
                }
                Err(e) => bad.push(format!("{name}: {e}")),
            }
        }
        if region::parse_name(&name).is_some() && chunks < 20_000 {
            let mut r = Region::open(e.path()).unwrap();
            for c in r.chunks().copied().collect::<Vec<_>>() {
                let raw = r.read(c.x, c.z).unwrap().unwrap();
                find_long(&raw, &["InhabitedTime"]).unwrap();
                if chunks % 10 == 0 {
                    assert!(NbtFile::parse_raw(&raw).unwrap().to_raw().unwrap() == raw, "{name} {} {}", c.x, c.z);
                }
                chunks += 1;
            }
        }
    }
    println!("{files} files, {chunks} chunks, unreadable: {bad:?}");
    assert!(files + chunks > 0);
}
