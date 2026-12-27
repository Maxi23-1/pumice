//! Microsoft, Xbox Live and the Minecraft services in one small local server.
//!
//! Every token it hands out contains `SECRET`, so a leak is easy to find.

use crate::pixels::{self, tests::numbered};
use crate::{Endpoints, KeySource, Secret, Wiring};
use base64::Engine;
use parking_lot::Mutex;
use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const CLIENT: &str = "c0a80101-1111-4222-8333-444444444444";
pub const UUID: &str = "11112222-3333-4444-8555-666677778888";
pub const CAPE: &str = "cape-one";

pub fn texture(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub auth: String,
    pub body: Vec<u8>,
}

impl Request {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    fn form(&self) -> HashMap<String, String> {
        url::form_urlencoded::parse(&self.body).into_owned().collect()
    }
}

pub struct World {
    pub base: String,
    /// Drop every connection.
    pub down: bool,
    /// `path` -> answers used before the normal behaviour, in order.
    pub scripted: HashMap<&'static str, VecDeque<(u16, String)>>,
    /// Set by the test from the address the launcher wants to open.
    pub challenge: String,
    pub redirect: String,
    /// Errors of the device flow before it succeeds.
    pub device: VecDeque<&'static str>,
    pub refresh: String,
    pub issued: u32,
    pub token_seconds: i64,
    pub name: String,
    pub skin: Option<(String, &'static str)>,
    pub cape_active: bool,
    pub products: Vec<&'static str>,
    pub has_profile: bool,
    pub textures: HashMap<String, Vec<u8>>,
    pub log: Vec<Request>,
}

impl World {
    pub fn script(&mut self, path: &'static str, status: u16, body: impl Into<String>) {
        self.scripted.entry(path).or_default().push_back((status, body.into()));
    }
    pub fn count(&self, path: &str) -> usize {
        self.log.iter().filter(|r| r.path == path).count()
    }
    pub fn last(&self, path: &str) -> Request {
        self.log.iter().rev().find(|r| r.path == path).cloned().unwrap_or_else(|| panic!("nobody called {path}"))
    }
    fn tokens(&mut self) -> Value {
        self.issued += 1;
        self.refresh = format!("SECRET-refresh-{}", self.issued);
        json!({"token_type": "Bearer", "expires_in": 3599, "access_token": format!("SECRET-ms-{}", self.issued), "refresh_token": self.refresh})
    }
    fn profile(&self) -> Value {
        let url = |id: &str| format!("http://textures.minecraft.net/texture/{id}");
        let skins: Vec<_> =
            self.skin.iter().map(|(id, variant)| json!({"id": "s", "state": "ACTIVE", "url": url(id), "variant": variant})).collect();
        json!({
            "id": UUID.replace('-', ""),
            "name": self.name,
            "skins": skins,
            "capes": [{"id": CAPE, "state": if self.cape_active { "ACTIVE" } else { "INACTIVE" }, "url": url(&texture(9)), "alias": "Migrator"}],
        })
    }

    fn answer(&mut self, r: &Request) -> (u16, Vec<u8>) {
        if let Some(a) = self.scripted.iter_mut().find(|(p, _)| **p == r.path).and_then(|(_, q)| q.pop_front()) {
            return (a.0, a.1.into_bytes());
        }
        let json = |s: u16, v: Value| (s, v.to_string().into_bytes());
        let bearer = r.auth.strip_prefix("Bearer SECRET-mc-").is_some_and(|n| n == self.issued.to_string());
        match (r.method.as_str(), r.path.as_str()) {
            ("POST", "/ms/token") => {
                let f = r.form();
                assert_eq!(f["client_id"], CLIENT);
                assert!(!f.contains_key("client_secret"), "public clients have no secret");
                let bad = |e: &str| json(400, json!({"error": e, "error_description": "AADSTS50000: SECRET-in-description"}));
                match f["grant_type"].as_str() {
                    "authorization_code" => {
                        let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(&f["code_verifier"]));
                        if f["code"] != "SECRET-code" || hash != self.challenge || f["redirect_uri"] != self.redirect {
                            return bad("invalid_grant");
                        }
                        json(200, self.tokens())
                    }
                    "refresh_token" if f["refresh_token"] == self.refresh => json(200, self.tokens()),
                    "refresh_token" => bad("invalid_grant"),
                    _ => match self.device.pop_front() {
                        Some(e) => bad(e),
                        None if f["device_code"] == "SECRET-device" => json(200, self.tokens()),
                        None => bad("bad_verification_code"),
                    },
                }
            }
            ("POST", "/ms/devicecode") => json(
                200,
                json!({"device_code": "SECRET-device", "user_code": "ABCD-1234", "verification_uri": "https://www.microsoft.com/link", "expires_in": 900, "interval": 1, "message": "x"}),
            ),
            ("POST", "/xbl") => {
                let v: Value = serde_json::from_slice(&r.body).unwrap();
                assert_eq!(v["Properties"]["RpsTicket"], format!("d=SECRET-ms-{}", self.issued));
                json(200, json!({"Token": "SECRET-xbl", "NotAfter": "x", "DisplayClaims": {"xui": [{"uhs": "hash"}]}}))
            }
            ("POST", "/xsts") => {
                let v: Value = serde_json::from_slice(&r.body).unwrap();
                assert_eq!(v["Properties"]["UserTokens"][0], "SECRET-xbl");
                json(200, json!({"Token": "SECRET-xsts", "DisplayClaims": {"xui": [{"uhs": "hash", "xid": "2535"}]}}))
            }
            ("POST", "/mc/authentication/login_with_xbox") => {
                assert_eq!(r.text(), r#"{"identityToken":"XBL3.0 x=hash;SECRET-xsts"}"#);
                json(200, json!({"username": "x", "access_token": format!("SECRET-mc-{}", self.issued), "expires_in": self.token_seconds}))
            }
            ("GET", "/mc/minecraft/profile/lookup/name/Friend") => {
                json(200, json!({"id": "aaaabbbbccccdddd8eeeffff00001111", "name": "Friend"}))
            }
            ("GET", p) if p.starts_with("/mc/minecraft/profile/lookup/") => json(404, json!({"errorMessage": "no"})),
            (_, p) if p.starts_with("/mc/") && !bearer => json(401, json!({"error": "UNAUTHORIZED"})),
            ("GET", "/mc/entitlements/mcstore") => {
                json(200, json!({"items": self.products.iter().map(|n| json!({"name": n, "signature": "x"})).collect::<Vec<_>>()}))
            }
            ("GET", "/mc/minecraft/profile") if !self.has_profile => json(404, json!({"error": "NOT_FOUND"})),
            ("GET", "/mc/minecraft/profile") => json(200, self.profile()),
            ("POST", "/mc/minecraft/profile/skins") => {
                let slim = r.text().contains("\r\n\r\nslim\r\n");
                self.skin = Some((texture(5), if slim { "SLIM" } else { "CLASSIC" }));
                json(200, self.profile())
            }
            ("DELETE", "/mc/minecraft/profile/skins/active") => {
                self.skin = None;
                json(200, self.profile())
            }
            ("PUT" | "DELETE", "/mc/minecraft/profile/capes/active") => {
                self.cape_active = r.method == "PUT";
                json(200, self.profile())
            }
            ("GET", "/session/session/minecraft/profile/aaaabbbbccccdddd8eeeffff00001111") => {
                let t = json!({"textures": {"SKIN": {"url": format!("http://textures.minecraft.net/texture/{}", texture(2)), "metadata": {"model": "slim"}}}});
                let value = base64::engine::general_purpose::STANDARD.encode(t.to_string());
                json(200, json!({"id": "x", "name": "Friend", "properties": [{"name": "textures", "value": value}]}))
            }
            ("GET", p) if p.starts_with("/p2s/library/skins?") => {
                let skin = |id: &str, name: &str, hd: bool| json!({"id": id, "name": name, "model": "slim", "hd": hd, "author": {"username": "Ana", "display_name": null}, "page_url": format!("https://app.photo2skin.com/skin/{id}")});
                json(
                    200,
                    json!({"pages": 1, "skins": [skin("aaaa1111", "Blue\nWizard", false), skin("bbbb2222", "Too big", true), skin("cccc3333", "Sexy elf", false)]}),
                )
            }
            ("GET", "/p2s/library/skins/aaaa1111/skin.png") => (200, self.textures[&texture(5)].clone()),
            ("GET", "/p2s/library/skins/dddd4444/skin.png") => (200, b"<html>not a picture</html>".to_vec()),
            ("GET", p) if p.starts_with("/free/skins?") => json(
                200,
                json!({"nextCursor": if p.contains("cursor=") { None } else { Some("second") }, "items": [
                    {"slug": "elf", "name": "Elf", "model": "classic", "tags": ["fantasy"], "textureUrl": format!("{}/free-files/11112222-elf.png", self.base), "author": {"handle": "Bo"}},
                    {"slug": "far", "name": "Elsewhere", "model": "classic", "tags": [], "textureUrl": "https://example.com/x.png", "author": null},
                ]}),
            ),
            ("GET", p) if p.starts_with("/mine/skins?") => {
                let skin = |n: u8, name: Option<&str>| json!({"uuid": "0123456789abcdef0123456789abcdef", "name": name, "texture": texture(n), "timestamp": 1});
                json(
                    200,
                    json!({"success": true, "skins": [skin(7, Some("archmc-3039d04")), skin(9, Some("Only a cape")), skin(8, None)], "pagination": {"next": {"after": "abc"}}}),
                )
            }
            ("GET", p) if p.starts_with("/tex/texture/") => match self.textures.get(&p[13..]) {
                Some(b) => (200, b.clone()),
                None => (404, vec![]),
            },
            _ => (404, b"<html>not here</html>".to_vec()),
        }
    }
}

async fn read_request(s: &mut TcpStream) -> Option<Request> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = s.read(&mut chunk).await.ok().filter(|n| *n > 0)?;
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let header =
        |name: &str| head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.to_owned()));
    let len: usize = header("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    while buf.len() < end + len {
        let n = s.read(&mut chunk).await.ok().filter(|n| *n > 0)?;
        buf.extend_from_slice(&chunk[..n]);
    }
    let mut first = head.split(' ');
    Some(Request {
        method: first.next()?.into(),
        path: first.next()?.into(),
        auth: header("authorization").unwrap_or_default(),
        body: buf[end..end + len].to_vec(),
    })
}

pub struct Lab {
    pub dir: tempfile::TempDir,
    pub ctx: Ctx,
    pub api: Registry,
    pub assets: AssetRegistry,
    pub world: Arc<Mutex<World>>,
    pub opened: Arc<Mutex<Vec<String>>>,
    wiring: Wiring,
}

impl Lab {
    pub async fn new() -> Self {
        Self::with_keys(KeySource::Fixed(Secret::new([42; 32]))).await
    }

    pub async fn with_keys(keys: KeySource) -> Self {
        let mut other = numbered(64, 64);
        other.put_pixel(0, 0, image::Rgba([9, 9, 9, 255]));
        let world = Arc::new(Mutex::new(World {
            base: String::new(),
            down: false,
            scripted: HashMap::new(),
            challenge: String::new(),
            redirect: String::new(),
            device: VecDeque::new(),
            refresh: String::new(),
            issued: 0,
            token_seconds: 86400,
            name: "Maxi".into(),
            skin: Some((texture(1), "CLASSIC")),
            cape_active: true,
            products: vec!["product_minecraft", "game_minecraft"],
            has_profile: true,
            textures: HashMap::from([
                (texture(1), pixels::encode(&numbered(64, 64)).unwrap()),
                (texture(2), pixels::encode(&pixels::tests::slim_skin()).unwrap()),
                (texture(5), pixels::encode(&other).unwrap()),
                (texture(7), pixels::encode(&crate::person::draw(uuid::Uuid::from_u128(7), crate::SkinVariant::Slim)).unwrap()),
                (texture(9), pixels::encode(&image::RgbaImage::new(64, 32)).unwrap()),
            ]),
            log: vec![],
        }));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        world.lock().base = base.clone();
        let w = world.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let w = w.clone();
                tokio::spawn(async move {
                    if w.lock().down {
                        return;
                    }
                    let Some(r) = read_request(&mut s).await else { return };
                    let (status, body) = {
                        let mut w = w.lock();
                        w.log.push(r.clone());
                        w.answer(&r)
                    };
                    let head = format!("HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                    let _ = s.write_all(head.as_bytes()).await;
                    let _ = s.write_all(&body).await;
                    let _ = s.shutdown().await;
                });
            }
        });
        let opened = Arc::new(Mutex::new(vec![]));
        let o = opened.clone();
        let wiring = Wiring {
            endpoints: Endpoints {
                microsoft: format!("{base}/ms"),
                xbox: format!("{base}/xbl"),
                xsts: format!("{base}/xsts"),
                minecraft: format!("{base}/mc"),
                session: format!("{base}/session"),
                textures: format!("{base}/tex"),
                photo2skin: format!("{base}/p2s"),
                mc_skins_free: format!("{base}/free"),
                mc_skins_free_files: format!("{base}/free-files"),
                mineskin: format!("{base}/mine"),
            },
            keys,
            build_client_id: Some(CLIENT.into()),
            open_url: Arc::new(move |u| {
                o.lock().push(u.to_owned());
                Ok(())
            }),
            poll_second: Duration::from_millis(5),
        };
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        ctx.set_ext(wiring.clone());
        let (mut api, mut assets) = (Registry::default(), AssetRegistry::default());
        crate::register(&mut api);
        crate::register_assets(&mut assets);
        Self { dir, ctx, api, assets, world, opened, wiring }
    }

    /// Close and open the launcher on the same data folder.
    pub fn restart(&mut self) {
        self.ctx = App::for_tests(self.dir.path());
        self.ctx.set_ext(self.wiring.clone());
    }

    pub fn rewire(&self, f: impl FnOnce(&mut Wiring)) {
        let mut w = self.wiring.clone();
        f(&mut w);
        self.ctx.set_ext(w);
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.api.call(&self.ctx, method, params).await
    }

    /// Call a method that starts a task and wait for its result.
    pub async fn run(&self, method: &str, params: Value) -> Result<Value> {
        let t = self.call(method, params).await?;
        self.ctx.tasks.wait_ok(t["id"].as_str().unwrap()).await
    }

    /// Start a browser sign-in and play the browser's part up to the redirect.
    pub async fn start_browser(&self) -> (String, String, String) {
        let start = self.call("accounts.login", json!({})).await.unwrap();
        let u = url::Url::parse(start["url"].as_str().unwrap()).unwrap();
        let q: HashMap<_, _> = u.query_pairs().into_owned().collect();
        let mut w = self.world.lock();
        w.challenge = q["code_challenge"].clone();
        w.redirect = q["redirect_uri"].clone();
        (start["loginId"].as_str().unwrap().into(), q["redirect_uri"].clone(), q["state"].clone())
    }

    pub async fn sign_in(&self) -> Result<Value> {
        let (id, redirect, state) = self.start_browser().await;
        let r = self.ctx.net.client().get(format!("{redirect}/?code=SECRET-code&state={state}")).send().await.unwrap();
        assert!(r.status().is_success());
        self.ctx.tasks.wait_ok(&id).await
    }

    pub async fn accounts(&self) -> Vec<Value> {
        self.call("accounts.list", Value::Null).await.unwrap().as_array().unwrap().clone()
    }

    /// Make the saved Minecraft token end in `minutes`.
    pub async fn age_token(&self, minutes: i64) {
        self.world.lock().token_seconds = minutes * 60;
        self.run("accounts.refresh", json!({})).await.unwrap();
        self.world.lock().token_seconds = 86400;
    }
}
