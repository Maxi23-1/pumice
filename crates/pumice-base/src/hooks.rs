//! Lets a lower crate announce something that a higher crate reacts to, without depending on it.

use crate::app::{App, Ctx};
use crate::error::Result;
use crate::text::Text;
use parking_lot::RwLock;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Fut = Pin<Box<dyn Future<Output = Result<()>> + Send>>;
type BeforeChange = Arc<dyn Fn(Ctx, String, Text) -> Fut + Send + Sync>;

#[derive(Default)]
pub struct Hooks {
    before_change: RwLock<Vec<BeforeChange>>,
}

/// Run `f(ctx, instance, reason)` before the content of an instance changes.
pub fn on_before_change<F, Fu>(ctx: &App, f: F)
where
    F: Fn(Ctx, String, Text) -> Fu + Send + Sync + 'static,
    Fu: Future<Output = Result<()>> + Send + 'static,
{
    ctx.ext::<Hooks>().before_change.write().push(Arc::new(move |c, i, r| Box::pin(f(c, i, r))));
}

/// Call this once per user action, before touching mods, packs, configs or versions. A failing
/// listener is logged and never blocks the change itself.
pub async fn before_change(ctx: &Ctx, instance: &str, reason: Text) {
    let listeners = ctx.ext::<Hooks>().before_change.read().clone();
    for f in listeners {
        if let Err(e) = f(ctx.clone(), instance.to_string(), reason.clone()).await {
            tracing::warn!(instance, "before-change listener failed: {e}");
        }
    }
}
