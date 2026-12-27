//! Named secrets for the rest of the launcher, such as a CurseForge API key.
//!
//! Crates that must not depend on this one get [`read`] and [`write`] passed in by the core.

use crate::secret::Secret;
use crate::state::state;
use pumice_base::prelude::*;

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

/// Blocking version of [`get`], for code that has no `Ctx` type of its own to await on.
pub fn read(ctx: &Ctx, name: &str) -> Result<Option<String>> {
    Ok(state(ctx).vault.get(&key(name)?)?.map(Secret::into_inner))
}

/// Blocking version of [`put`] and [`delete`]: no value deletes the secret.
pub fn write(ctx: &Ctx, name: &str, value: Option<&str>) -> Result<()> {
    let (vault, key) = (&state(ctx).vault, key(name)?);
    match value {
        Some(v) => vault.put(&key, &v.to_string().into()),
        None => vault.delete(&key),
    }
}
