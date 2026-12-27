use super::{app, server};
use crate::model::Software;
use crate::store;
use crate::tunnels::playit::{self, AgentTunnel, Answer, Update, read_answer, read_message};
use crate::tunnels::{self, StartTunnelParams, TunnelKind, TunnelTarget};
use pumice_base::prelude::*;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Shapes from playit-agent 2.1.1, `packages/playit-ipc/src/{ipc,model}.rs`.
#[test]
fn agent_messages() {
    assert!(read_message(r#"{"message_kind":"hello","data":{"protocol":{"ipc_version":3,"capabilities":[]}}}"#).is_empty());
    let running = json!({"state": "running", "data": {"version": "2.1.1", "tunnels": [
        {"id": "7c1e2a40-0f6b-4d2e-9a61-3b5f8e2d1c01", "display_address": "fast-cat.gl.joinmc.link", "destination": "127.0.0.1:25565", "is_disabled": false, "disabled_reason": null},
        {"id": "7c1e2a40-0f6b-4d2e-9a61-3b5f8e2d1c02", "display_address": "x.ply.gg:1234", "destination": "[::1]:8080", "is_disabled": true, "disabled_reason": "over limit"}
    ], "pending_tunnels": [], "notices": [], "account_status": "guest", "agent_id": "a", "login_link": "https://playit.gg/login/x", "start_time": 1}});
    let first = json!({"message_kind": "response", "data": {"ipc_version": 3, "request_id": 1, "response": {"type": "subscribe", "data": {
        "protocol": {"ipc_version": 3, "capabilities": []},
        "snapshot": {"status": {"phase": "running"}, "lifecycle": running, "stats": {"bytes_in": 5, "bytes_out": 7, "active_tcp": 1, "active_udp": 0}}}}}});
    let got = read_message(&first.to_string());
    assert_eq!(got[1], Update::Traffic { received: 5, sent: 7, open: 1 });
    let Update::Running { tunnels, login } = &got[0] else { panic!("{got:?}") };
    assert_eq!(tunnels[0], AgentTunnel { address: "fast-cat.gl.joinmc.link".into(), port: Some(25565), disabled: None });
    assert_eq!((tunnels[1].port, tunnels[1].disabled.as_deref()), (Some(8080), Some("over limit")));
    assert_eq!(login.as_deref(), Some("https://playit.gg/login/x"));

    let event = |l: Value| {
        read_message(&json!({"message_kind": "event", "data": {"ipc_version": 3, "event": {"type": "lifecycle", "data": l}}}).to_string())
    };
    assert_eq!(event(json!({"state": "waiting_for_secret"})), [Update::BadKey]);
    assert_eq!(
        event(json!({"state": "has_invalid_secret", "data": {"code": "invalid_secret", "message": "no", "retryable": false}})),
        [Update::BadKey]
    );
    assert_eq!(event(json!({"state": "disabled_over_limit", "data": {"message": "4 agents"}})), [Update::OverLimit("4 agents".into())]);
    assert_eq!(event(json!({"state": "starting"})), [Update::Starting]);
    for odd in ["", "x", "{}", r#"{"message_kind":"event"}"#, r#"{"message_kind":"response","data":{"response":{"type":"new"}}}"#] {
        assert!(read_message(odd).is_empty(), "{odd}");
    }
}

#[test]
fn web_answers() {
    assert_eq!(read_answer(r#"{"status":"success","data":"WaitingForUserVisit"}"#).unwrap(), Answer::Success(json!("WaitingForUserVisit")));
    assert_eq!(read_answer(r#"{"status":"success","data":{"secret_key":"ab"}}"#).unwrap(), Answer::Success(json!({"secret_key": "ab"})));
    assert_eq!(read_answer(r#"{"status":"fail","data":"CodeExpired"}"#).unwrap(), Answer::Fail("CodeExpired".into()));
    assert!(read_answer(r#"{"status":"error","data":{"type":"auth","message":"x"}}"#).is_err());
    assert!(read_answer("<html>").is_err());
}

/// A web server with one file.
async fn serve(body: &'static [u8]) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let _ = s.read(&mut [0; 4096]).await;
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await;
            let _ = s.write_all(body).await;
        }
    });
    url
}

#[tokio::test]
async fn a_changed_program_is_refused() {
    let (d, ctx) = app();
    let url = serve(b"not the agent").await;
    let good: &'static str = Box::leak(hex::encode(Sha256::digest(b"not the agent")).into_boxed_str());
    let real = playit::agent("windows", "x86_64").unwrap();
    // The size of the published file, or its digest: either one gives the fake away.
    for (size, sha256) in [(real.size, real.sha256), (13, real.sha256)] {
        let dir = d.path().join("tool");
        let f = playit::download_of(&playit::Agent { size, sha256, ..real }, &url, &dir);
        assert!(ctx.net.fetch(&f, &TaskCtx::silent()).await.is_err());
        assert!(!f.dest.exists(), "nothing is left to run");
    }
    let f = playit::download_of(&playit::Agent { size: 13, sha256: good, ..real }, &url, &d.path().join("tool"));
    ctx.net.fetch(&f, &TaskCtx::silent()).await.unwrap();
    assert!(f.dest.exists());
    for (os, arch) in [("windows", "x86_64"), ("windows", "aarch64"), ("linux", "x86_64"), ("linux", "aarch64"), ("macos", "aarch64")] {
        assert_eq!(playit::agent(os, arch).unwrap().sha256.len(), 64);
    }
    assert!(playit::agent("freebsd", "x86_64").is_none());
}

#[tokio::test]
async fn nothing_leaves_without_consent() {
    let (_d, ctx) = app();
    server(&ctx, "t", Software::Paper);
    let p = |kind, consent, port: Option<u16>| StartTunnelParams {
        server: port.is_none().then(|| "t".into()),
        port,
        kind: Some(kind),
        consent,
        accept_risk: false,
        relay: None,
        relay_password: None,
    };
    for kind in [TunnelKind::Direct, TunnelKind::Playit, TunnelKind::Bore, TunnelKind::E4mc] {
        let e = tunnels::start(&ctx, p(kind, false, None)).await.unwrap_err();
        assert_eq!((e.code, e.key.as_deref()), (ErrorCode::PermissionDenied, Some("error.tunnels.consent")));
        assert!(e.details.unwrap()["text"]["en"].as_str().unwrap().len() > 50);
        // Even with it, there has to be something to share. A refused start is not remembered.
        assert_eq!(tunnels::start(&ctx, p(kind, true, None)).await.unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(tunnels::start(&ctx, p(kind, true, Some(super::free_port()))).await.unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(tunnels::start(&ctx, p(kind, false, None)).await.unwrap_err().code, ErrorCode::PermissionDenied);
    }
    assert_eq!(tunnels::start(&ctx, p(TunnelKind::Tailscale, true, None)).await.unwrap_err().code, ErrorCode::Unsupported);
    assert!(tunnels::status(&ctx).is_empty());
    assert!(tunnels::stop(&ctx, &TunnelTarget { server: Some("t".into()), port: None }).await.is_err());
    assert!(store::get(&ctx, "t").is_ok());
}

/// The whole way of a friend, against the real relays: a program that only answers the server list,
/// on this computer's own address, for a few seconds.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "uses the public relays"]
async fn live_friends_can_join() {
    let (_d, ctx) = app();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            tokio::spawn(async move {
                let text = r#"{"version":{"name":"1.21.4","protocol":769},"players":{"max":5,"online":0},"description":"test"}"#;
                let mut answer = vec![0, text.len() as u8];
                answer.extend(text.as_bytes());
                answer.insert(0, answer.len() as u8);
                // Handshake, question, and a number to send back. All of them are short.
                for step in 0..3 {
                    let Ok(n) = s.read_u8().await else { return };
                    let mut b = vec![0; n as usize];
                    let _ = s.read_exact(&mut b).await;
                    match step {
                        1 => drop(s.write_all(&answer).await),
                        2 => drop(s.write_all(&[&[n], &b[..]].concat()).await),
                        _ => {}
                    }
                }
            });
        }
    });
    let target = TunnelTarget { server: None, port: Some(port) };
    let mut addresses = vec![];
    // The public relay of bore is often away, so its turns only count when it is there.
    let bore = tokio::net::TcpStream::connect((tunnels::bore::PUBLIC_SERVER, tunnels::bore::CONTROL_PORT)).await.is_ok();
    println!("bore.pub answers: {bore}");
    let kinds = [None, Some(TunnelKind::Bore), Some(TunnelKind::Bore)];
    for kind in kinds.into_iter().take(if bore { 3 } else { 1 }) {
        let p = StartTunnelParams {
            server: None,
            port: Some(port),
            kind,
            consent: true,
            accept_risk: false,
            relay: None,
            relay_password: None,
        };
        let t = tunnels::start(&ctx, p).await.unwrap();
        let st = ctx.tasks.wait_ok(&t.id).await.unwrap();
        println!("{} {}", st["kind"], st["address"]);
        let r = tunnels::test(&ctx, &target).await.unwrap();
        println!("reachable {} in {:?} ms", r.reachable, r.latency_ms);
        assert!(r.reachable, "{}", r.explanation.en);
        assert!(tunnels::status(&ctx)[0].latency_ms.is_some());
        addresses.push(r.address);
        tunnels::stop(&ctx, &target).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    assert!(addresses[0].ends_with(".e4mc.link"));
    if bore {
        assert_eq!(addresses[1], addresses[2], "the port is asked for again");
    }
}
