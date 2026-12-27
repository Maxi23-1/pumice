//! `pumice serve`: the method registry over HTTP on the loopback interface.
//!
//! Used to develop the interface in a normal browser and to drive the launcher from other
//! programs. Every request needs the token printed at start-up, and only loopback is bound.

use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event as Sse, KeepAlive};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, body::Bytes};
use pumice_core::Pumice;
use pumice_core::base::prelude::*;
use std::collections::HashMap;
use std::convert::Infallible;
use tokio::sync::broadcast::error::RecvError;

#[derive(Clone)]
struct Srv {
    pumice: Pumice,
    token: Arc<str>,
    origin: Option<Arc<str>>,
}

pub async fn run(pumice: Pumice, port: u16, token: Option<String>, origin: Option<String>) -> Result<()> {
    let token: Arc<str> = token.unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string()).into();
    let state = Srv { pumice, token: token.clone(), origin: origin.map(Into::into) };
    let app = Router::new()
        .route("/rpc/{method}", post(rpc))
        .route("/events", get(events))
        .route("/asset/{*path}", get(asset))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.ctx("Opening the local port")?;
    let addr = listener.local_addr()?;
    crate::out::line(&json!({ "url": format!("http://{addr}"), "token": &*token }));
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

/// Token check, plus CORS for the one origin that was allowed on the command line. The Host
/// check stops DNS rebinding.
async fn guard(State(s): State<Srv>, req: Request, next: Next) -> Response {
    let origin_ok = s.origin.as_deref().and_then(|o| {
        let sent = req.headers().get(header::ORIGIN)?.to_str().ok()?;
        (sent == o).then(|| o.to_string())
    });
    let cors = |mut r: Response| {
        if let Some(v) = origin_ok.as_deref().and_then(|o| HeaderValue::from_str(o).ok()) {
            let h = r.headers_mut();
            h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
            h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("authorization, content-type"));
        }
        // Also without a match: a browser must not reuse an answer made for another origin.
        r.headers_mut().insert(header::VARY, HeaderValue::from_static("origin"));
        r
    };
    if req.method() == Method::OPTIONS {
        return cors(StatusCode::NO_CONTENT.into_response());
    }
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h.starts_with("127.0.0.1:") || h.starts_with("localhost:"));
    let bearer = req.headers().get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer "));
    // EventSource and <img> cannot send headers.
    let in_query = req.uri().query().and_then(|q| q.split('&').find_map(|p| p.strip_prefix("token=")));
    let token_ok = bearer.or(in_query).is_some_and(|t| same(t.as_bytes(), s.token.as_bytes()));
    if !host_ok || !token_ok {
        return cors(error(Error::denied("Missing or wrong token")));
    }
    cors(next.run(req).await)
}

/// Comparison whose duration does not depend on where the difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn error(e: Error) -> Response {
    let status = match e.code {
        ErrorCode::NotFound => StatusCode::NOT_FOUND,
        ErrorCode::InvalidInput => StatusCode::BAD_REQUEST,
        ErrorCode::AuthRequired => StatusCode::UNAUTHORIZED,
        ErrorCode::PermissionDenied => StatusCode::FORBIDDEN,
        ErrorCode::Conflict => StatusCode::CONFLICT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    (status, json_headers(), serde_json::to_string(&e).unwrap_or_default()).into_response()
}

fn json_headers() -> HeaderMap {
    HeaderMap::from_iter([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))])
}

async fn rpc(State(s): State<Srv>, Path(method): Path<String>, body: Bytes) -> Response {
    let params = if body.is_empty() {
        Value::Null
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return error(Error::invalid(format!("The body is not JSON: {e}"))),
        }
    };
    match s.pumice.call_raw(&method, params).await {
        Ok(text) => (json_headers(), text).into_response(),
        Err(e) => error(e),
    }
}

async fn events(State(s): State<Srv>, Query(_q): Query<HashMap<String, String>>) -> Response {
    let rx = s.pumice.ctx.events.subscribe();
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(e) => {
                    let data = serde_json::to_string(&e).unwrap_or_default();
                    return Some((Ok::<_, Infallible>(Sse::default().data(data)), rx));
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return None,
            }
        }
    });
    axum::response::Sse::new(stream).keep_alive(KeepAlive::default()).into_response()
}

async fn asset(State(s): State<Srv>, req: Request) -> Response {
    let full = req.uri().path_and_query().map(|p| p.as_str()).unwrap_or_default();
    match s.pumice.asset(full.strip_prefix("/asset").unwrap_or(full)).await {
        Ok(a) => {
            let cache = if a.immutable { "public, max-age=31536000, immutable" } else { "no-cache" };
            ([(header::CONTENT_TYPE, a.mime), (header::CACHE_CONTROL, cache)], Body::from(a.bytes)).into_response()
        }
        Err(e) => error(e),
    }
}
