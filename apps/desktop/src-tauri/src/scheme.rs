//! `pumice-asset://`: images and theme files for the webview.
//!
//! Tauri treats documents from custom schemes as local, so this one must never serve a page:
//! only passive types are allowed, and every answer carries a CSP that disables scripts.

use pumice_core::Pumice;
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

const PASSIVE: &[&str] = &["image/", "font/", "text/css"];

pub fn handle<R: Runtime>(ctx: UriSchemeContext<'_, R>, req: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let pumice = ctx.app_handle().state::<Pumice>().inner().clone();
    let path = req.uri().path_and_query().map(|p| p.as_str().to_owned()).unwrap_or_default();
    tauri::async_runtime::spawn(async move {
        let base = Response::builder()
            .header(header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
        let r = match pumice.asset(&path).await {
            Ok(a) if PASSIVE.iter().any(|p| a.mime.starts_with(p)) => base
                .header(header::CONTENT_TYPE, a.mime)
                .header(header::CACHE_CONTROL, if a.immutable { "public, max-age=31536000, immutable" } else { "no-cache" })
                .body(a.bytes),
            Ok(_) => base.status(StatusCode::FORBIDDEN).body(vec![]),
            Err(_) => base.status(StatusCode::NOT_FOUND).body(vec![]),
        };
        if let Ok(r) = r {
            responder.respond(r);
        }
    });
}
