//! Small instances made of generated files.

use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::prelude::*;
use std::collections::BTreeMap;

pub fn app(dir: &Path) -> Ctx {
    App::for_tests(dir)
}

pub fn instance(ctx: &Ctx, id: &str, mc: &str) -> Arc<Instance> {
    let loader = Loader { kind: LoaderKind::Fabric, version: "0.17.0".into() };
    ctx.instances.create(Instance::new(id.into(), id.to_uppercase(), mc.into(), Some(loader))).unwrap()
}

pub fn put(ctx: &Ctx, id: &str, path: &str, content: &str) {
    let f = ctx.paths.game_dir(id).join(path);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    // Replaced, not edited: that is what programs do with archives.
    let _ = std::fs::remove_file(&f);
    std::fs::write(f, content).unwrap();
}

pub fn get(ctx: &Ctx, id: &str, path: &str) -> Option<String> {
    std::fs::read(ctx.paths.game_dir(id).join(path)).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn del(ctx: &Ctx, id: &str, path: &str) {
    std::fs::remove_file(ctx.paths.game_dir(id).join(path)).unwrap();
}

/// Everything in the game folder.
pub fn tree(ctx: &Ctx, id: &str) -> BTreeMap<String, String> {
    let game = ctx.paths.game_dir(id);
    walkdir::WalkDir::new(&game)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| (fsx::rel_str(&game, e.path()).unwrap(), String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned()))
        .collect()
}

/// A mod with real metadata.
pub fn jar(ctx: &Ctx, id: &str, file: &str, mod_id: &str, version: &str, depends: &[&str]) {
    use std::io::Write;
    let f = ctx.paths.game_dir(id).join(file);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(&f);
    let deps: BTreeMap<&str, &str> = depends.iter().map(|d| (*d, "*")).collect();
    let meta = json!({ "schemaVersion": 1, "id": mod_id, "version": version, "name": format!("Mod {mod_id}"), "depends": deps });
    let mut z = zip::ZipWriter::new(std::fs::File::create(f).unwrap());
    z.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(meta.to_string().as_bytes()).unwrap();
    z.finish().unwrap();
}
