//! Offline accounts: when they are allowed, their names and their UUIDs.

use crate::msa;
use crate::records::AccountsFile;
use md5::{Digest, Md5};
use pumice_base::prelude::*;
use uuid::Uuid;

/// Offline play is for people who own the game. Checked when an account is added and again when
/// the game starts, because the rule belongs to the installation and not to a button.
pub fn check_allowed(ctx: &Ctx, file: &AccountsFile) -> Result<()> {
    if file.ownership_verified_at.is_some() {
        return Ok(());
    }
    if msa::client_id(ctx).is_some() {
        return Err(Error::denied(
            "Offline accounts need a Microsoft account that owns Minecraft on this installation first",
        )
        .key("error.accounts.offlineNeedsOwner")
        .hint("Sign in once with Microsoft. After that, offline accounts work without a connection."));
    }
    if ctx.settings.get().owns_game {
        return Ok(());
    }
    Err(Error::denied("Confirm that you own Minecraft: Java Edition before using an offline account")
        .key("error.accounts.offlineNeedsConfirmation")
        .hint("This build cannot check it with Microsoft, so it asks you once. The setting is `ownsGame`."))
}

/// `any_name` allows what vanilla names do not, for servers with their own rules.
pub fn check_name(name: &str, any_name: bool) -> Result<()> {
    let bad = |message: &str, hint: &str| Err(Error::invalid(message).key("error.accounts.badName").hint(hint));
    if any_name {
        // The login packet of the game cannot carry more than 16 characters.
        let len = name.encode_utf16().count();
        if len == 0 || len > 16 {
            return bad("A player name has 1 to 16 characters", "The game cannot send longer names to a server.");
        }
        if name.trim() != name || name.chars().any(char::is_control) {
            return bad(
                "A player name cannot start or end with a space",
                "Remove spaces and line breaks around the name.",
            );
        }
        return Ok(());
    }
    let ok = (3..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if ok {
        Ok(())
    } else {
        bad(
            "A player name has 3 to 16 letters, digits or underscores",
            "Some servers accept other names. Allow unusual names to use this one anyway.",
        )
    }
}

/// What the game and offline-mode servers compute: MD5 of the name as a version 3 UUID, without
/// the namespace that `Uuid::new_v3` would add.
pub fn uuid_of(name: &str) -> Uuid {
    let mut b: [u8; 16] = Md5::digest(format!("OfflinePlayer:{name}")).into();
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    Uuid::from_bytes(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_match_the_game() {
        for (name, want) in [
            ("Notch", "b50ad385-829d-3141-a216-7e7d7539ba7f"),
            ("Steve", "5627dd98-e6be-3c21-b8a8-e92344183641"),
            ("Player", "a01e3843-e521-3998-958a-f459800e4d11"),
        ] {
            assert_eq!(uuid_of(name).to_string(), want);
        }
        assert_ne!(uuid_of("steve"), uuid_of("Steve"));
    }

    #[test]
    fn names() {
        for good in ["abc", "Notch", "a_1234567890_bcd"] {
            assert!(check_name(good, false).is_ok(), "{good}");
        }
        for bad in ["", "ab", "with space", "ñandu", "a_1234567890_bcde", "a-b-c"] {
            assert!(check_name(bad, false).is_err(), "{bad}");
        }
        assert!(check_name("Ñandú uno", true).is_ok());
        assert!(check_name("x", true).is_ok());
        for bad in ["", " x", "x\n", "12345678901234567"] {
            assert!(check_name(bad, true).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn policy() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let wire = |id: Option<&str>| {
            ctx.set_ext(crate::Wiring { build_client_id: id.map(str::to_owned), ..Default::default() });
        };
        let mut file = AccountsFile::default();
        wire(None);
        assert_eq!(
            check_allowed(&ctx, &file).unwrap_err().key.as_deref(),
            Some("error.accounts.offlineNeedsConfirmation")
        );
        ctx.settings.update(|s| s.owns_game = true).unwrap();
        assert!(check_allowed(&ctx, &file).is_ok());
        wire(Some("c0a80101-1111-4222-8333-444444444444"));
        assert_eq!(check_allowed(&ctx, &file).unwrap_err().key.as_deref(), Some("error.accounts.offlineNeedsOwner"));
        file.ownership_verified_at = Some(1);
        assert!(check_allowed(&ctx, &file).is_ok());
    }
}
