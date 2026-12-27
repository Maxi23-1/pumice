//! Small differences between systems when starting programs.

/// `CREATE_NO_WINDOW`: console programs started by a windowed launcher would flash a terminal.
#[cfg(windows)]
pub const NO_WINDOW: u32 = 0x0800_0000;
/// `CREATE_NEW_PROCESS_GROUP`: Ctrl+C in the terminal that runs the launcher must not reach the game.
#[cfg(windows)]
pub const NEW_GROUP: u32 = 0x0000_0200;
/// `ABOVE_NORMAL_PRIORITY_CLASS`.
#[cfg(windows)]
pub const ABOVE_NORMAL: u32 = 0x0000_8000;

pub fn hide_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Keep the launcher's own variables, some of them secret, away from the game and from commands.
pub fn private_env(cmd: &mut std::process::Command) {
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("PUMICE_") {
            cmd.env_remove(k);
        }
    }
}

/// Let the program and everything it starts be ended together. For `end_tree`.
pub fn own_group(cmd: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    // Windows remembers who started whom.
    #[cfg(not(unix))]
    let _ = cmd;
}

/// End a program started with `own_group`, and the programs it started. Ending only the shell would
/// leave the command it runs behind.
pub fn end_tree(pid: u32) {
    let mut c;
    #[cfg(windows)]
    {
        c = std::process::Command::new("taskkill");
        c.args(["/F", "/T", "/PID", &pid.to_string()]);
    }
    #[cfg(not(windows))]
    {
        c = std::process::Command::new("kill");
        c.args(["-KILL", "--", &format!("-{pid}")]);
    }
    hide_window(&mut c);
    if let Err(e) = c.stdin(std::process::Stdio::null()).output() {
        tracing::warn!("a command could not be ended: {e}");
    }
}

/// A shell command written by the user. The text reaches the shell exactly as typed.
pub fn shell(line: &str) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("cmd.exe");
        // `/s` with outer quotes is the documented way to keep inner quotes intact.
        c.raw_arg(format!("/d /s /c \"{line}\""));
        c.creation_flags(NO_WINDOW);
        c
    }
    #[cfg(not(windows))]
    {
        let mut c = std::process::Command::new("/bin/sh");
        c.arg("-c").arg(line);
        c
    }
}

/// Split a wrapper command such as `prime-run --flag "two words"` into arguments.
pub fn split_words(line: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur: Option<String> = None;
    let mut quote: Option<char> = None;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                cur.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => out.extend(cur.take()),
            (None, c) => cur.get_or_insert_default().push(c),
        }
    }
    out.extend(cur);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(split_words(r#"wrap --a "b c" 'd e'f "" "#), ["wrap", "--a", "b c", "d ef", ""]);
        assert!(split_words("   ").is_empty());
        assert_eq!(split_words(r#""C:\Program Files\x.exe" -y"#), [r"C:\Program Files\x.exe", "-y"]);
    }

    #[test]
    fn shell_keeps_quotes() {
        let out = shell("echo \"a b\"").output().unwrap();
        let s = String::from_utf8_lossy(&out.stdout);
        assert!(s.trim().trim_matches('"') == "a b", "{s}");
    }
}
