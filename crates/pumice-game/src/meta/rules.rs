//! Which libraries and arguments apply to this machine.

use super::model::{Arg, Rule};
use crate::platform::{Arch, Platform, compare_dotted};
use std::cmp::Ordering;

/// Answers whether a feature flag such as `has_custom_resolution` is on for this launch.
pub type Features<'a> = &'a dyn Fn(&str) -> bool;

pub fn no_features(_: &str) -> bool {
    false
}

/// No rules means yes. Otherwise start at no, and the last rule that matches decides.
pub fn allowed(rules: &[Rule], p: &Platform, features: Features) -> bool {
    let mut ok = rules.is_empty();
    for r in rules {
        if matches(r, p, features) {
            ok = r.action == "allow";
        }
    }
    ok
}

fn matches(r: &Rule, p: &Platform, features: Features) -> bool {
    if !r.unknown.is_empty() {
        return false;
    }
    if let Some(os) = &r.os {
        if !os.unknown.is_empty() || os.name.as_deref().is_some_and(|n| n != p.mojang_os()) {
            return false;
        }
        // The only value ever used is `x86`, and it means a 32-bit system.
        if os.arch.as_deref().is_some_and(|a| Arch::parse(a) != Some(p.arch)) {
            return false;
        }
        if let Some(re) = &os.version
            && !regex::Regex::new(re).is_ok_and(|re| re.is_match(&p.version))
        {
            return false;
        }
        if let Some(range) = &os.version_range {
            // Mojang writes the same version as the end of one range and the start of the next.
            let below = range.min.as_deref().is_some_and(|m| compare_dotted(&p.version, m) == Ordering::Less);
            let above = range.max.as_deref().is_some_and(|m| compare_dotted(&p.version, m) != Ordering::Less);
            if below || above {
                return false;
            }
        }
    }
    r.features.iter().all(|(name, want)| features(name) == *want)
}

/// The values of every argument that applies, in order, placeholders untouched.
pub fn select<'a>(args: &'a [Arg], p: &Platform, features: Features) -> Vec<&'a str> {
    let mut out = Vec::new();
    for a in args {
        match a {
            Arg::Plain(s) => out.push(s.as_str()),
            Arg::Ruled { rules, value } if allowed(rules, p, features) => {
                out.extend(value.as_slice().iter().map(String::as_str));
            }
            Arg::Ruled { .. } => {}
        }
    }
    out
}

/// True when the version file knows this feature flag at all.
pub fn mentions_feature(args: &[Arg], name: &str) -> bool {
    args.iter().any(|a| matches!(a, Arg::Ruled { rules, .. } if rules.iter().any(|r| r.features.contains_key(name))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{Os, fake};
    use serde_json::json;

    fn rules(v: serde_json::Value) -> Vec<Rule> {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn matrix() {
        let win = fake(Os::Windows, Arch::X64, "10.0.26300");
        let win_old = fake(Os::Windows, Arch::X64, "10.0.16299");
        let win_edge = fake(Os::Windows, Arch::X64, "10.0.17134");
        let win7 = fake(Os::Windows, Arch::X86, "6.1.7601");
        let win_arm = fake(Os::Windows, Arch::Arm64, "10.0.26300");
        let mac = fake(Os::Macos, Arch::Arm64, "15.2");
        let mac_old = fake(Os::Macos, Arch::X64, "10.5.8");
        let linux = fake(Os::Linux, Arch::X64, "6.8.0-45-generic");
        let all = [&win, &win_old, &win_edge, &win7, &win_arm, &mac, &mac_old, &linux];
        let check = |v: serde_json::Value, want: [bool; 8]| {
            let r = rules(v.clone());
            let got: Vec<bool> = all.iter().map(|p| allowed(&r, p, &no_features)).collect();
            assert_eq!(got, want, "{v}");
        };
        const T: bool = true;
        const F: bool = false;
        check(json!([]), [T; 8]);
        check(json!([{"action": "allow"}]), [T; 8]);
        check(json!([{"action": "allow", "os": {"name": "windows"}}]), [T, T, T, T, T, F, F, F]);
        check(json!([{"action": "allow", "os": {"name": "osx"}}]), [F, F, F, F, F, T, T, F]);
        check(json!([{"action": "allow"}, {"action": "disallow", "os": {"name": "osx"}}]), [T, T, T, T, T, F, F, T]);
        // Real shape in old files: everyone, except one ancient macOS version.
        check(
            json!([{"action": "allow"}, {"action": "disallow", "os": {"name": "osx", "version": "^10\\.5\\.\\d$"}}]),
            [T, T, T, T, T, T, F, T],
        );
        check(json!([{"action": "allow", "os": {"name": "windows", "version": "^10\\."}}]), [T, T, T, F, T, F, F, F]);
        check(json!([{"action": "allow", "os": {"arch": "x86"}}]), [F, F, F, T, F, F, F, F]);
        check(
            json!([{"action": "allow", "os": {"name": "windows", "versionRange": {"min": "10.0.17134"}}}]),
            [T, F, T, F, T, F, F, F],
        );
        check(
            json!([{"action": "allow", "os": {"name": "windows", "versionRange": {"max": "10.0.17134"}}}]),
            [F, T, F, T, F, F, F, F],
        );
        // Conditions from the future never match by accident.
        check(json!([{"action": "allow", "os": {"name": "windows", "edition": "pro"}}]), [F; 8]);
        check(json!([{"action": "allow", "moon": "full"}]), [F; 8]);
        check(json!([{"action": "allow", "os": {"version": "(broken"}}]), [F; 8]);
    }

    #[test]
    fn features() {
        let p = fake(Os::Windows, Arch::X64, "10.0.26300");
        let args: Vec<Arg> = serde_json::from_value(json!([
            "--a",
            {"rules": [{"action": "allow", "features": {"is_demo_user": true}}], "value": "--demo"},
            {"rules": [{"action": "allow", "features": {"has_custom_resolution": true}}], "value": ["--width", "${resolution_width}"]},
            {"value": ["always"]}
        ]))
        .unwrap();
        assert_eq!(select(&args, &p, &no_features), ["--a", "always"]);
        assert_eq!(
            select(&args, &p, &|f| f == "has_custom_resolution"),
            ["--a", "--width", "${resolution_width}", "always"]
        );
        assert!(mentions_feature(&args, "is_demo_user"));
        assert!(!mentions_feature(&args, "is_quick_play_realms"));
    }
}
