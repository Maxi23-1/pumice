//! End-to-end tests against [`fake`], through the same registry that the UI and the CLI use.

mod catalogue;
mod fake;
mod live;
mod signin;
mod wear;

use pumice_base::prelude::*;

#[test]
fn methods_are_documented_and_have_schemas() {
    let mut r = Registry::default();
    crate::register(&mut r);
    for m in r.iter() {
        assert!(m.name.starts_with("accounts.") || m.name.starts_with("skins."));
        assert!(m.doc.len() > 10 && m.params_schema().is_object() && m.result_schema().is_object());
        assert!(m.scope.plugin_forbidden() || !matches!(m.scope, Scope::AccountsWrite));
    }
    let api = r.export().to_string();
    assert!(!api.contains("access_token") && !api.contains("accessToken"), "no method can return a token");
}
