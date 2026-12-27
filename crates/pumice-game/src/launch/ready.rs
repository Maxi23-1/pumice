//! Recognise the moment the game becomes usable, from what it writes to its log.
//!
//! No version says "the menu is open". Loading ends with a burst of lines that differ by era:
//!
//! - since 1.6: the sound engine starts and the picture atlases are created, in either order,
//! - Alpha 1.0 to 1.5: the sound library starts, sometimes followed by texture animations,
//! - before that there is no sound and hardly any output.

/// Watches log messages until the main menu or a world is there.
#[derive(Debug, Default)]
pub struct Ready {
    /// From before the game had sound.
    silent: bool,
    /// The resource loader of 1.6 and newer is at work, so atlases will follow.
    modern: bool,
    sound: bool,
    atlas: bool,
    /// Time of the last sign that loading is ending.
    last: Option<i64>,
    done: bool,
}

/// Loading prints its last lines close together. After this much silence, it is over.
const QUIET: i64 = 400;
/// Old versions print less, so their pauses are longer.
const QUIET_OLD: i64 = 900;
const QUIET_SILENT: i64 = 2000;

impl Ready {
    /// `silent` for versions from before sound was added.
    pub fn new(silent: bool) -> Self {
        Self { silent, ..Self::default() }
    }

    /// Look at one message. Returns the moment, once it is certain.
    pub fn line(&mut self, msg: &str, t: i64) -> Option<i64> {
        if self.done {
            return None;
        }
        // In a world there is no doubt left.
        if msg.contains("logged in with entity id") || msg.contains(" joined the game") {
            return self.finish(t);
        }
        let due = self.due(t);
        if msg.contains("Reloading ResourceManager") {
            // Mod loaders load everything twice. What came before was not the end.
            *self = Self { modern: true, ..Self::new(self.silent) };
        } else if msg.contains("Sound engine started") || msg.contains("OpenAL initialized") {
            self.sound = true;
            self.last = Some(t);
        } else if msg.contains("-atlas") && msg.contains("Created: ") {
            (self.atlas, self.modern) = (true, true);
            self.last = Some(t);
        } else if self.silent || self.sound && !self.modern && msg.contains("Found animation info for: ") {
            self.last = Some(t);
        } else if let Some(at) = due {
            return self.finish(at);
        }
        None
    }

    /// Nothing was printed for a while; `now` is the current time.
    pub fn idle(&mut self, now: i64) -> Option<i64> {
        self.due(now).filter(|_| !self.done).and_then(|at| self.finish(at))
    }

    /// The end of loading, if it was long enough ago to be sure.
    fn due(&self, now: i64) -> Option<i64> {
        let quiet = match (self.sound, self.atlas) {
            _ if self.silent => QUIET_SILENT,
            (true, true) => QUIET,
            (true, false) if !self.modern => QUIET_OLD,
            _ => return None,
        };
        self.last.filter(|l| now - l > quiet)
    }

    fn finish(&mut self, t: i64) -> Option<i64> {
        self.done = true;
        Some(t)
    }
}
