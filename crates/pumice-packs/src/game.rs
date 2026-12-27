//! The one place that calls the game crate, so that tests never download Minecraft.

use futures_util::future::BoxFuture;
use pumice_base::prelude::*;

type Install = Arc<dyn Fn(Ctx, String, TaskCtx) -> BoxFuture<'static, Result<()>> + Send + Sync>;

/// How the game itself gets installed after a pack is in place.
pub struct GameInstaller(Install);

impl GameInstaller {
    pub fn new(f: impl Fn(Ctx, String, TaskCtx) -> BoxFuture<'static, Result<()>> + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }
}

impl Default for GameInstaller {
    fn default() -> Self {
        Self::new(|ctx, id, task| Box::pin(async move { pumice_game::install::install(&ctx, &id, false, &task).await }))
    }
}

pub async fn install(ctx: &Ctx, instance: &str, task: &TaskCtx) -> Result<()> {
    let run = ctx.ext::<GameInstaller>().0.clone();
    run(ctx.clone(), instance.to_string(), task.clone()).await
}

/// Java version of a release of the game, when it is known without trouble. Written in manifests
/// as information, so a failure is not one.
pub async fn required_java(ctx: &Ctx, mc_version: &str) -> Option<u32> {
    if cfg!(test) {
        return None;
    }
    pumice_game::meta::required_java(ctx, mc_version).await.ok()
}
