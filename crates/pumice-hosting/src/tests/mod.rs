//! Tests that need more than one module.

mod files;
mod lines;
mod live_servers;
mod properties;
mod running;
mod tunnels;

use crate::model::*;
use crate::{eula, store};
use pumice_base::instance::JavaChoice;
use pumice_base::prelude::*;

pub fn app() -> (tempfile::TempDir, Ctx) {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    (d, ctx)
}

/// An installed server with an accepted licence, on a port of its own.
pub fn server(ctx: &Ctx, id: &str, software: Software) -> Server {
    let s = Server {
        id: id.into(),
        name: format!("My {id}"),
        software,
        mc_version: "1.21.4".into(),
        build: Some("7".into()),
        experimental: false,
        java_major: 21,
        java: JavaChoice::Auto,
        memory_mb: 1024,
        jvm_preset: JvmPreset::Auto,
        jvm_args: vec![],
        recommended_flags: vec![],
        launch_args: vec!["-jar".into(), "server.jar".into(), "nogui".into()],
        port: free_port(),
        auto_restart: false,
        keep_running: false,
        backups: BackupPolicy::default(),
        content: vec![],
        icon: None,
        notes: String::new(),
        created_at: 1,
        last_started: None,
        from_instance: None,
        startups: vec![],
        taken_out: Default::default(),
        proving: false,
    };
    store::save(ctx, &s).unwrap();
    eula::accept(&store::dir(ctx, id)).unwrap();
    s
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// A jar with these files.
pub fn jar(path: &Path, files: &[(&str, &str)]) {
    let mut w = pumice_base::zipx::Writer::create(path).unwrap();
    for (n, c) in files {
        w.add_bytes(n, c.as_bytes()).unwrap();
    }
    w.finish().unwrap();
}

#[test]
fn every_schema_can_be_generated() {
    let mut r = Registry::default();
    crate::register(&mut r);
    let api = r.export();
    let names: Vec<&String> = api["methods"].as_object().unwrap().keys().collect();
    assert_eq!(names.iter().filter(|n| n.starts_with("hosting.")).count(), 41);
    assert_eq!(names.iter().filter(|n| n.starts_with("tunnels.")).count(), 7);
    for m in ["hosting.delete", "hosting.kill", "hosting.content.remove", "hosting.deleteBackup"] {
        assert_eq!(api["methods"][m]["destructive"], true, "{m}");
    }
}
