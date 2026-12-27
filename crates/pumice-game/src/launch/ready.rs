//! Recognise the moment the game becomes usable, from what it writes to its log.
//!
//! No version says "the menu is open". Loading ends with a burst of lines that differ by era:
//!
//! - since 1.7: "Sound engine started" and the picture atlases are created, in either order,
//! - Alpha 1.0 to 1.6: only the sound library reports, sometimes followed by texture animations,
//! - before that there is no sound and hardly any output.
//!
//! Rust Edition says it in one line, "first frame after".

/// Watches log messages until the main menu or a world is there.
#[derive(Debug, Default)]
pub struct Ready {
    /// From before the game had sound.
    silent: bool,
    /// Rust Edition.
    rust: bool,
    /// The sound library is there.
    sound: bool,
    /// 1.7 or newer, so atlases will come.
    engine: bool,
    atlas: bool,
    /// Time of the last sign that loading is ending.
    last: Option<i64>,
    done: bool,
}

/// Milliseconds of silence that mean loading is over. A busy computer pauses for a second between two
/// atlases. Waiting longer does not blur the result: the moment is that of the last line.
const QUIET: i64 = 1500;
/// Up to 1.6. Long enough for a slow computer to print the line that only newer versions have.
const QUIET_OLD: i64 = 2000;
/// From before the game had sound. Such a version is there almost at once.
const QUIET_SILENT: i64 = 2000;
/// Rust Edition, in case the line about the first frame changes one day.
const QUIET_RUST: i64 = 15_000;

impl Ready {
    /// `silent` for versions from before sound was added.
    pub fn new(silent: bool) -> Self {
        Self { silent, ..Self::default() }
    }

    pub fn rust() -> Self {
        Self { rust: true, ..Self::default() }
    }

    /// Look at one message. Returns the moment, once it is certain.
    pub fn line(&mut self, msg: &str, t: i64) -> Option<i64> {
        if self.done {
            return None;
        }
        if self.rust {
            if msg.starts_with("Horizon: first frame after ") {
                return self.finish(t);
            }
            if msg.starts_with("Horizon: resources loaded in ") {
                self.last = Some(t);
            }
            return None;
        }
        // In a world there is no doubt left.
        if msg.contains("logged in with entity id") || msg.contains(" joined the game") {
            return self.finish(t);
        }
        // The first versions print their frame rate every second.
        if self.silent && msg.split_once(" fps, ").is_some_and(|(n, _)| n.parse::<u32>().is_ok()) {
            return self.finish(t);
        }
        let due = self.due(t);
        if msg.contains("Reloading ResourceManager") {
            // Mod loaders load everything twice. What came before was not the end.
            *self = Self::new(self.silent);
        } else if msg.contains("Sound engine started") || msg.contains("Error starting SoundSystem") {
            // The second one comes from computers that have nothing to play sound with.
            (self.sound, self.engine) = (true, true);
            self.last = Some(t);
        } else if msg.contains("OpenAL initialized") {
            self.sound = true;
            self.last = Some(t);
        } else if msg.contains("-atlas") && msg.contains("Created: ") {
            self.atlas = true;
            self.last = Some(t);
        } else if self.silent || self.sound && !self.engine && msg.contains("Found animation info for: ") {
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
            _ if self.rust => QUIET_RUST,
            _ if self.silent => QUIET_SILENT,
            (true, true) => QUIET,
            (true, false) if !self.engine => QUIET_OLD,
            _ => return None,
        };
        self.last.filter(|l| now - l > quiet)
    }

    fn finish(&mut self, t: i64) -> Option<i64> {
        self.done = true;
        Some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Milliseconds and message, taken from real runs on this era's version. Returns the moment and
    /// when it was known, with a look at the clock every 100 ms as in a real run.
    fn run(silent: bool, log: &[(i64, &str)]) -> Option<(i64, i64)> {
        let mut r = Ready::new(silent);
        let mut next = log.iter().peekable();
        for now in (0..120_000).step_by(100) {
            while let Some((t, m)) = next.next_if(|(t, _)| *t <= now) {
                if let Some(at) = r.line(m, *t) {
                    return Some((at, now));
                }
            }
            if let Some(at) = r.idle(now) {
                return Some((at, now));
            }
        }
        None
    }

    #[test]
    fn every_era() {
        let vulkan = [
            (13246, "Reloading ResourceManager: vanilla, vanilla"),
            (14717, "OpenAL initialized on device OpenAL Soft on Headset"),
            (14720, "Sound engine started"),
            (14721, "Created: 512x256x0 minecraft:textures/atlas/particles.png-atlas"),
            (14768, "Created: 2048x2048x4 minecraft:textures/atlas/blocks.png-atlas"),
            (14772, "Signaling authentication rejected; reconnect disabled for this service"),
        ];
        assert_eq!(run(false, &vulkan), Some((14768, 16300)));
        // A computer under load pauses between the atlases.
        let forge = [
            (35813, "Reloading ResourceManager: vanilla, mod_resources"),
            (41891, "Sound engine started"),
            (42023, "Created: 512x256x4 minecraft:textures/atlas/beds.png-atlas"),
            (43010, "Created: 128x128x0 minecraft:textures/atlas/mob_effects.png-atlas"),
        ];
        assert_eq!(run(false, &forge).unwrap().0, 43010);
        // The atlas comes long after the sound.
        let v1_8 = [
            (10638, "Reloading ResourceManager: Default"),
            (13253, "OpenAL initialized."),
            (13292, "Sound engine started"),
            (24210, "Created: 512x512 textures-atlas"),
        ];
        assert_eq!(run(false, &v1_8).unwrap().0, 24210);
        let v1_6 = [
            (1998, "2026-12-27 06:45:49 [CLIENT] [INFO] Reloading ResourceManager: Default"),
            (2590, "OpenAL initialized."),
            (3487, "2026-12-27 06:45:51 [CLIENT] [SEVERE] Realms: Server not available!"),
        ];
        assert_eq!(run(false, &v1_6).unwrap().0, 2590);
        let v1_5 = [
            (5539, "Starting up SoundSystem..."),
            (5821, "OpenAL initialized."),
            (6387, "2026-12-27 06:02:35 [CLIENT] [INFO] Found animation info for: textures/blocks/lava_flow.txt"),
            (6549, "2026-12-27 06:02:35 [CLIENT] [INFO] Found animation info for: textures/items/compass.txt"),
            (7165, "java.net.UnknownHostException: assets.minecraft.net"),
        ];
        assert_eq!(run(false, &v1_5).unwrap().0, 6549);
        let beta = [(2778, "OpenAL initialized."), (3856, "Failed to add pack.mcmeta")];
        assert_eq!(run(false, &beta).unwrap().0, 2778);
        assert_eq!(run(true, &[(900, "Setting gameDir to: x")]).unwrap().0, 900);
        assert_eq!(run(true, &[(1656, "java.io.FileNotFoundException: level.dat"), (3478, "582 fps, 694")]).unwrap().0, 3478);
    }

    #[test]
    fn loaders_that_load_twice() {
        let log = [
            (11047, "Reloading ResourceManager: Default, FMLFileResourcePack:Forge Mod Loader"),
            (11402, "(STDOUT) [paulscode.sound.SoundSystemLogger:message:69]: OpenAL initialized."),
            (11747, "Sound engine started"),
            (14714, "Created: 16x16 textures/blocks-atlas"),
            (14780, "Reloading ResourceManager: Default, FMLFileResourcePack:Forge Mod Loader"),
            (15100, "Created: 256x256 textures/items-atlas"),
            (15537, "(STDOUT) [paulscode.sound.SoundSystemLogger:message:69]: OpenAL initialized."),
            (15915, "Sound engine started"),
        ];
        assert_eq!(run(false, &log).unwrap().0, 15915);
    }

    #[test]
    fn worlds_and_silence() {
        assert_eq!(run(false, &[(50_000, "Alex[local:E:1] logged in with entity id 12 at (0, 64, 0)")]), Some((50_000, 50_000)));
        assert_eq!(run(false, &[(1000, "Reloading ResourceManager: vanilla"), (2000, "Sound engine started")]), None, "no atlas, no menu");
        assert_eq!(run(false, &[]), None);
        assert_eq!(run(true, &[]), None);
    }

    #[test]
    fn rust_edition() {
        let mut r = Ready::rust();
        assert_eq!(r.line("Horizon 0.1.0", 0), None);
        assert_eq!(r.line("Horizon: resources loaded in 11.8s; 37840 block states, 1686 items", 16_000), None);
        assert_eq!(r.idle(18_000), None);
        assert_eq!(r.line("Horizon: first frame after 2078 ms", 19_000), Some(19_000));
        let mut other = Ready::rust();
        other.line("Horizon: resources loaded in 11.8s; 37840 block states, 1686 items", 16_000);
        assert_eq!(other.idle(32_000), Some(16_000));
    }

    #[test]
    fn a_computer_without_sound() {
        let log = [
            (9000, "Error starting SoundSystem. Turning off sounds & music"),
            (9100, "Created: 512x256x0 minecraft:textures/atlas/paintings.png-atlas"),
            (9300, "Created: 1024x512x0 minecraft:textures/atlas/gui.png-atlas"),
        ];
        assert_eq!(run(false, &log).map(|(at, _)| at), Some(9300));
    }
}
