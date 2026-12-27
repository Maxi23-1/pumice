//! Named secrets for the rest of the launcher, such as a CurseForge API key.
//!
//! Crates that must not depend on this one take a [`Reader`] and a [`Writer`]; the core passes
//! [`reader`] and [`writer`] to them.

use crate::secret::Secret;
use crate::state::state;
use pumice_base::prelude::*;
use std::future::Future;
use std::pin::Pin;

type Fut<T> = Pin<Box<dyn Future<Output = Result<T>> + Send>>;
/// `(ctx, name)` -> the secret, if it was ever saved.
pub type Reader = Arc<dyn Fn(Ctx, String) -> Fut<Option<String>> + Send + Sync>;
/// `(ctx, name, value)`; `None` deletes it.
pub type Writer = Arc<dyn Fn(Ctx, String, Option<String>) -> Fut<()> + Send + Sync>;

/// Keeps these names apart from account tokens, which cannot be read through this module.
fn key(name: &str) -> Result<String> {
    let ok = !name.is_empty()
        && name.len() <= 100
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if ok { Ok(format!("named:{name}")) } else { Err(Error::invalid("That is not a valid name for a secret")) }
}

pub async fn get(ctx: &Ctx, name: &str) -> Result<Option<Secret<String>>> {
    let (vault, key) = (state(ctx).vault.clone(), key(name)?);
    fsx::blocking(move || vault.get(&key)).await
}

pub async fn put(ctx: &Ctx, name: &str, value: Secret<String>) -> Result<()> {
    let (vault, key) = (state(ctx).vault.clone(), key(name)?);
    fsx::blocking(move || vault.put(&key, &value)).await
}

pub async fn delete(ctx: &Ctx, name: &str) -> Result<()> {
    let (vault, key) = (state(ctx).vault.clone(), key(name)?);
    fsx::blocking(move || vault.delete(&key)).await
}

pub fn reader() -> Reader {
    Arc::new(|ctx, name| Box::pin(async move { Ok(get(&ctx, &name).await?.map(Secret::into_inner)) }))
}

pub fn writer() -> Writer {
    Arc::new(|ctx, name, value| {
        Box::pin(async move {
            match value {
                Some(v) => put(&ctx, &name, v.into()).await,
                None => delete(&ctx, &name).await,
            }
        })
    })
}
