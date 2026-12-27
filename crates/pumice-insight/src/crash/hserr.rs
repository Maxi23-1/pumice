//! Parser for `hs_err_pid*.log`, the file the JVM leaves when it dies in native code.

#[derive(Debug, Clone, Default)]
pub struct HsErr {
    /// `EXCEPTION_ACCESS_VIOLATION`, `SIGSEGV`, `Out of Memory Error`, ...
    pub signal: String,
    /// `ig9icd64.dll+0x1234`, without the frame type letter.
    pub problem: String,
    pub problem_line: u32,
    pub java: Option<String>,
    pub command: String,
    pub os: Option<String>,
    pub cpu: Option<String>,
    /// Native libraries loaded in the process, file names only.
    pub libraries: Vec<String>,
    /// Java and native frames, top first.
    pub frames: Vec<String>,
    pub insufficient_memory: bool,
}

impl HsErr {
    pub fn looks_like(text: &str) -> bool {
        text.contains("A fatal error has been detected by the Java Runtime Environment")
            || text.contains("There is insufficient memory for the Java Runtime Environment")
    }

    pub fn parse(text: &str) -> Self {
        let mut h = Self::default();
        let mut want_problem = false;
        let mut section = "";
        for (i, line) in text.lines().enumerate() {
            let t = line.trim();
            if let Some(c) = line.strip_prefix('#') {
                let c = c.trim();
                if want_problem && !c.is_empty() {
                    h.problem = bracket(c).unwrap_or(c).to_string();
                    h.problem_line = i as u32 + 1;
                    want_problem = false;
                } else if c.starts_with("Problematic frame") {
                    want_problem = true;
                } else if c.contains("insufficient memory") {
                    h.insufficient_memory = true;
                } else if h.signal.is_empty()
                    && (c.starts_with("EXCEPTION_") || c.starts_with("SIG") || c.starts_with("Internal Error") || c.contains("(0x"))
                {
                    h.signal = c.split([' ', '(']).next().unwrap_or(c).to_string();
                } else if let Some(v) = c.strip_prefix("JRE version:") {
                    // `Java(TM) SE Runtime Environment (25.0.2+10) (build 25.0.2+10-LTS-69)`
                    h.java = v
                        .split('(')
                        .find(|p| p.starts_with(|c: char| c.is_ascii_digit()))
                        .and_then(|p| p.split(')').next())
                        .map(str::to_string);
                }
                continue;
            }
            if let Some(v) = line.strip_prefix("Command Line:") {
                h.command = v.trim().into();
            } else if let Some(v) = line.strip_prefix("Host:") {
                h.cpu = Some(v.trim().into());
            } else if let Some(v) = line.strip_prefix("OS:") {
                h.os = Some(v.trim().into()).filter(|s: &String| !s.is_empty());
                section = "os";
            } else if section == "os" && h.os.is_none() && !t.is_empty() {
                h.os = Some(t.into());
            } else if line.starts_with("Dynamic libraries:") {
                section = "libs";
            } else if line.starts_with("Native frames:") || line.starts_with("Java frames:") {
                section = "frames";
            } else if t.is_empty() {
                if section != "os" {
                    section = "";
                }
            } else if section == "libs" {
                if let Some(name) = t.rsplit(['\\', '/']).next().filter(|n| n.contains(".dll") || n.contains(".so") || n.contains(".dylib"))
                    && h.libraries.len() < 1000
                {
                    h.libraries.push(name.to_string());
                }
            } else if section == "frames" && h.frames.len() < 60 {
                h.frames.push(t.into());
            }
        }
        h
    }

    /// `ig9icd64.dll` from `ig9icd64.dll+0x1234`.
    pub fn library(&self) -> Option<&str> {
        self.problem.split('+').next().filter(|s| s.contains('.') && !s.contains(' '))
    }
}

fn bracket(s: &str) -> Option<&str> {
    let (_, r) = s.split_once('[')?;
    r.split_once(']').map(|(v, _)| v)
}
