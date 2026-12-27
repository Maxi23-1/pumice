//! The built-in knowledge base. Order does not matter; `beats` hides vaguer rules.
//!
//! Texts are written for a twelve-year-old: what happened, then what to do about it.

use crate::crash::engine::{Cond, FixAction, FixTemplate, Rule, SuspectFrom};
use pumice_base::prelude::*;

fn list(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}
pub(super) fn line(p: &str) -> Cond {
    Cond::Line { pattern: p.into() }
}
pub(super) fn ex(class: &str) -> Cond {
    Cond::Exception { class: class.into(), message: None }
}
pub(super) fn exm(class: &str, message: &str) -> Cond {
    Cond::Exception { class: class.into(), message: Some(message.into()) }
}
fn frame(p: &str) -> Cond {
    Cond::Frame { pattern: p.into() }
}
fn code(codes: &[i32]) -> Cond {
    Cond::ExitCode { codes: codes.into() }
}
fn together(a: &[&str], b: &[&str]) -> Cond {
    Cond::Together { a: list(a), b: list(b) }
}
pub(super) fn var(name: &str) -> SuspectFrom {
    SuspectFrom::Var { name: name.into() }
}
use SuspectFrom::{Reported, Stack};

impl Rule {
    pub(super) fn new(id: &str, confidence: f32, title: Text, explanation: Text) -> Self {
        Self {
            id: id.into(),
            confidence,
            all: vec![],
            any: vec![],
            none: vec![],
            title,
            explanation,
            suspects: vec![],
            fixes: vec![],
            beats: vec![],
        }
    }
    pub(super) fn all(mut self, c: impl Into<Vec<Cond>>) -> Self {
        self.all = c.into();
        self
    }
    pub(super) fn any(mut self, c: impl Into<Vec<Cond>>) -> Self {
        self.any = c.into();
        self
    }
    pub(super) fn none(mut self, c: impl Into<Vec<Cond>>) -> Self {
        self.none = c.into();
        self
    }
    pub(super) fn suspects(mut self, s: impl Into<Vec<SuspectFrom>>) -> Self {
        self.suspects = s.into();
        self
    }
    pub(super) fn fix(mut self, f: FixTemplate) -> Self {
        self.fixes.push(f);
        self
    }
    pub(super) fn beats(mut self, ids: &[&str]) -> Self {
        self.beats = list(ids);
        self
    }
}

pub(super) fn call(id: &str, method: &str, params: Value, label: Text, detail: Text) -> FixTemplate {
    let action = FixAction::Call { method: method.into(), params };
    FixTemplate { id: id.into(), label, detail, action, safe: true, auto: true, per_suspect: false }
}
pub(super) fn manual(id: &str, label: Text, detail: Text) -> FixTemplate {
    FixTemplate { id: id.into(), label, detail, action: FixAction::Manual, safe: true, auto: false, per_suspect: false }
}
fn link(id: &str, url: &str, label: Text, detail: Text) -> FixTemplate {
    FixTemplate { action: FixAction::Link { url: url.into() }, ..manual(id, label, detail) }
}

pub fn disable_mod() -> FixTemplate {
    FixTemplate {
        per_suspect: true,
        ..call(
            "disable-mod",
            "content.toggle",
            json!({"instance": "{instance}", "paths": ["{path}"], "enabled": false}),
            text!("crash.fix.disableMod", "Turn off {mod}"),
            text!(
                "crash.fix.disableMod.detail",
                "The mod stays in the folder but does not load. You can turn it on again at any time. If another mod needs it, turn that one off too."
            ),
        )
    }
}
pub fn bisect() -> FixTemplate {
    FixTemplate {
        auto: false,
        ..call(
            "bisect",
            "bisect.start",
            json!({"instance": "{instance}", "symptom": "crash"}),
            text!("crash.fix.bisect", "Find the guilty mod for me"),
            text!(
                "crash.fix.bisect.detail",
                "The launcher turns off half of the mods, you start the game, and it repeats until only one mod is left. Your mods go back to how they were at the end."
            ),
        )
    }
}
fn more_memory() -> FixTemplate {
    call(
        "more-memory",
        "instances.update",
        json!({"id": "{instance}", "overrides": {"memory": {"mode": "fixed", "min_mb": 1024, "max_mb": "{#moreMemoryMb}"}}}),
        text!("crash.fix.moreMemory", "Give the game {moreMemoryMb} MB of memory"),
        text!("crash.fix.moreMemory.detail", "Only this instance changes."),
    )
}
fn less_memory() -> FixTemplate {
    call(
        "less-memory",
        "instances.update",
        json!({"id": "{instance}", "overrides": {"memory": {"mode": "fixed", "min_mb": 1024, "max_mb": "{#lessMemoryMb}"}}}),
        text!("crash.fix.lessMemory", "Lower the game's memory to {lessMemoryMb} MB"),
        text!("crash.fix.lessMemory.detail", "Your computer needs some memory for itself too. Only this instance changes."),
    )
}
fn auto_memory() -> FixTemplate {
    call(
        "auto-memory",
        "instances.update",
        json!({"id": "{instance}", "overrides": {"memory": {"mode": "auto"}}}),
        text!("crash.fix.autoMemory", "Let the launcher choose the memory"),
        text!("crash.fix.autoMemory.detail", "It looks at your computer and your mods to pick a good amount."),
    )
}
pub(super) fn close_programs() -> FixTemplate {
    manual(
        "close-programs",
        text!("crash.fix.closePrograms", "Close other programs"),
        text!(
            "crash.fix.closePrograms.detail",
            "Browsers with many tabs, other games and video editors use a lot of memory. Close them and try again."
        ),
    )
}
fn repair() -> FixTemplate {
    call(
        "repair",
        "game.install",
        json!({"instance": "{instance}", "repair": true}),
        text!("crash.fix.repair", "Repair the game files"),
        text!("crash.fix.repair.detail", "Checks every file and downloads the broken ones again. Worlds and mods are not touched."),
    )
}
fn auto_java() -> FixTemplate {
    call(
        "auto-java",
        "instances.update",
        json!({"id": "{instance}", "java": {"mode": "auto"}}),
        text!("crash.fix.autoJava", "Use the right Java automatically"),
        text!("crash.fix.autoJava.detail", "The launcher downloads the Java version that this Minecraft version asks for."),
    )
}
fn install_java() -> FixTemplate {
    call(
        "install-java",
        "java.install",
        json!({"major": "{#java}"}),
        text!("crash.fix.installJava", "Download Java {java}"),
        text!("crash.fix.installJava.detail", "It is kept inside the launcher and does not change the rest of your computer."),
    )
}
fn reset_jvm() -> FixTemplate {
    call(
        "reset-jvm",
        "instances.update",
        json!({"id": "{instance}", "overrides": {"jvmArgs": [], "jvmPreset": "auto"}}),
        text!("crash.fix.resetJvm", "Remove the custom Java options"),
        text!("crash.fix.resetJvm.detail", "The launcher goes back to options that are known to work."),
    )
}
fn install_dependency() -> FixTemplate {
    call(
        "install-dependency",
        "content.install",
        json!({"instance": "{instance}", "items": [{"provider": "modrinth", "projectId": "{needsProject}"}]}),
        text!("crash.fix.installDependency", "Install {needs}"),
        text!("crash.fix.installDependency.detail", "Downloads the version that fits your game."),
    )
}
fn update_mods() -> FixTemplate {
    manual(
        "update-mods",
        text!("crash.fix.updateMods", "Update your mods"),
        text!(
            "crash.fix.updateMods.detail",
            "Open the Content tab and update everything. Mods made for the same Minecraft version and up to date rarely break each other."
        ),
    )
}
fn update_driver(url: &str) -> FixTemplate {
    link(
        "update-driver",
        url,
        text!("crash.fix.updateDriver", "Update the graphics driver"),
        text!("crash.fix.updateDriver.detail", "Download the driver from the maker's own page, install it and restart the computer."),
    )
}
/// `fix` is one of the repairs of `worlds.repair`.
fn repair_world(fix: &str) -> FixTemplate {
    FixTemplate {
        safe: false,
        auto: false,
        ..call(
            "repair-world",
            "worlds.repair",
            json!({"instance": "{instance}", "world": "{world}", "fixes": [fix]}),
            text!("crash.fix.repairWorld", "Try to repair the world"),
            text!(
                "crash.fix.repairWorld.detail",
                "Make a backup first. Parts that cannot be read are created again, so buildings there can be lost."
            ),
        )
    }
}
fn restore_backup() -> FixTemplate {
    manual(
        "restore-backup",
        text!("crash.fix.restoreBackup", "Go back to a backup of the world"),
        text!("crash.fix.restoreBackup.detail", "Open the Worlds tab and choose a backup from before the problem started."),
    )
}
fn restart_pc() -> FixTemplate {
    manual(
        "restart",
        text!("crash.fix.restart", "Restart the computer"),
        text!("crash.fix.restart.detail", "It sounds simple, but it closes whatever was left half open."),
    )
}
fn close_overlays() -> FixTemplate {
    manual(
        "close-overlays",
        text!("crash.fix.closeOverlays", "Close recording and overlay programs"),
        text!(
            "crash.fix.closeOverlays.detail",
            "Close RivaTuner, MSI Afterburner, Medal, OBS game capture and the Discord overlay, then start the game again. If it works, open them one by one to find which one it was."
        ),
    )
}

pub const NVIDIA: &str = "https://www.nvidia.com/Download/index.aspx";
pub const AMD: &str = "https://www.amd.com/en/support";
pub const INTEL: &str = "https://www.intel.com/content/www/us/en/support/detect.html";

const MIXIN_CONFIG: &str = r"(?P<config>[A-Za-z0-9_.\-]+\.json):[A-Za-z0-9_.$]+(?: from mod (?P<modId>[a-z0-9_-]+))?";

pub fn builtin() -> Vec<Rule> {
    let mut r = memory();
    r.extend(java());
    r.extend(dependencies());
    r.extend(mod_code());
    r.extend(worlds());
    r.extend(files());
    r.extend(graphics());
    r.extend(process());
    r.extend(network());
    r
}

fn memory() -> Vec<Rule> {
    vec![
        Rule::new(
            "oom-heap",
            0.97,
            text!("crash.oomHeap.title", "The game ran out of memory"),
            text!("crash.oomHeap.why", "Minecraft may only use the amount of memory (RAM) you give it. It filled all of it and had to stop. Many mods, big texture packs and a high render distance use more memory."),
        )
        .any([
            exm(r"^java\.lang\.OutOfMemoryError$", r"(?i)java heap space|^$|array size exceeds"),
            line(r"java\.lang\.OutOfMemoryError: Java heap space"),
        ])
        .fix(more_memory())
        .fix(close_programs())
        .fix(manual(
            "lower-settings",
            text!("crash.fix.lowerSettings", "Lower the render distance"),
            text!("crash.fix.lowerSettings.detail", "In the video settings, try 8 to 12 chunks, and turn off very large texture packs."),
        )),
        Rule::new(
            "oom-gc",
            0.96,
            text!("crash.oomGc.title", "The game was almost out of memory and could not keep up"),
            text!("crash.oomGc.why", "Java spent nearly all its time looking for free memory and found almost none, so it gave up. More memory for the game fixes this."),
        )
        .any([exm(r"OutOfMemoryError$", r"GC overhead limit exceeded"), line(r"OutOfMemoryError: GC overhead limit exceeded")])
        .fix(more_memory())
        .fix(close_programs())
        .beats(&["oom-heap"]),
        Rule::new(
            "oom-metaspace",
            0.95,
            text!("crash.oomMetaspace.title", "There was no room left for the code of your mods"),
            text!("crash.oomMetaspace.why", "Java keeps the code of the game and its mods in a special place called Metaspace. A custom Java option made that place too small."),
        )
        .any([exm(r"OutOfMemoryError$", r"Metaspace|Compressed class space"), line(r"OutOfMemoryError: (?:Metaspace|Compressed class space)")])
        .fix(reset_jvm())
        .beats(&["oom-heap"]),
        Rule::new(
            "oom-threads",
            0.93,
            text!("crash.oomThreads.title", "The computer could not start more work for the game"),
            text!("crash.oomThreads.why", "The game asked the system for one more thread and the system said no. This happens when the computer is nearly out of memory, often because the game was given too much of it, or when a mod starts threads without end."),
        )
        .any([exm(r"OutOfMemoryError$", r"unable to create (?:new )?native thread"), line(r"unable to create (?:new )?native thread")])
        .suspects([Stack])
        .fix(less_memory())
        .fix(close_programs())
        .fix(restart_pc())
        .beats(&["oom-heap", "native-memory"]),
        Rule::new(
            "oom-direct",
            0.93,
            text!("crash.oomDirect.title", "The game ran out of graphics buffer memory"),
            text!("crash.oomDirect.why", "Besides its normal memory, the game uses a second kind for chunks and textures, and that one filled up. A lower render distance helps, and so does giving the game more memory."),
        )
        .any([exm(r"OutOfMemoryError$", r"(?i)direct buffer memory|direct memory"), line(r"OutOfMemoryError: (?:Direct buffer memory|Cannot reserve [0-9]+ bytes of direct)")])
        .fix(more_memory())
        .beats(&["oom-heap"]),
        Rule::new(
            "native-memory",
            0.92,
            text!("crash.nativeMemory.title", "Your computer ran out of memory"),
            text!("crash.nativeMemory.why", "This time it was not the game's own limit: the whole computer had no memory left to give. Other programs were using it, or the game was given too much."),
        )
        .any([
            line(r"There is insufficient memory for the Java Runtime Environment"),
            line(r"Native memory allocation \([a-z]+\) failed to (?:map|allocate|commit|reserve)"),
            line(r"(?i)paging file is too small"),
            line(r"os::commit_memory\(.*failed"),
        ])
        .fix(less_memory())
        .fix(close_programs())
        .fix(restart_pc())
        .beats(&["oom-heap", "native-crash", "exit-1"]),
        Rule::new(
            "heap-too-big",
            0.96,
            text!("crash.heapTooBig.title", "The game was given more memory than your computer has free"),
            text!("crash.heapTooBig.why", "Java tried to reserve all the memory you chose and the computer did not have that much. Choose a smaller number."),
        )
        .any([
            line(r"Could not reserve enough space for (?:[0-9]+KB )?object heap"),
            line(r"Failed to (?:reserve|commit) memory for (?:the )?(?:heap|Java heap)"),
        ])
        .fix(less_memory())
        .fix(auto_memory())
        .beats(&["exit-1", "native-memory"]),
        Rule::new(
            "java-32bit",
            0.95,
            text!("crash.java32.title", "Java is the old 32-bit kind"),
            text!("crash.java32.why", "A 32-bit Java can only use a little memory, less than Minecraft needs. Your computer almost surely can run the 64-bit one, which the launcher can download."),
        )
        .any([
            line(r"The specified size exceeds the maximum representable size"),
            line(r"Invalid maximum heap size: -Xmx"),
            line(r"(?i)java version: [^,]+, .*32-bit|Java\(TM\) .*Client VM"),
        ])
        .fix(auto_java())
        .beats(&["heap-too-big", "bad-jvm-option", "exit-1"]),
        Rule::new(
            "heap-min-max",
            0.97,
            text!("crash.heapMinMax.title", "The minimum memory is higher than the maximum"),
            text!("crash.heapMinMax.why", "In the memory settings, the smallest amount is bigger than the largest one, so Java does not know what to do."),
        )
        .any([line(r"(?i)initial heap size set to a larger value than the maximum heap size|Incompatible (?:minimum|initial) and maximum heap sizes")])
        .fix(auto_memory())
        .beats(&["exit-1"]),
    ]
}

fn java() -> Vec<Rule> {
    vec![
        Rule::new(
            "java-too-old",
            0.98,
            text!("crash.javaTooOld.title", "This needs Java {java}"),
            text!("crash.javaTooOld.why", "Minecraft runs on a program called Java. The game or one of its mods was made for Java {java}, and an older one was used."),
        )
        .any([
            exm(r"UnsupportedClassVersionError$", r"(?:^|\s)(?P<cls>[\w/.$]+) has been compiled by a more recent version of the Java Runtime \(class file version (?P<classFile>[0-9.]+)\).*up to (?P<classFileMax>[0-9.]+)"),
            exm(r"UnsupportedClassVersionError$", r"Unsupported major\.minor version (?P<classFile>[0-9.]+)"),
            line(r"(?P<cls>[\w/.$]+) has been compiled by a more recent version of the Java Runtime \(class file version (?P<classFile>[0-9.]+)\).*up to (?P<classFileMax>[0-9.]+)"),
            line(r"Unsupported major\.minor version (?P<classFile>[0-9.]+)"),
            line(r"requires (?:at least )?(?:version )?\{?(?:java @ )?\[?>?=?(?P<java>[0-9]+)\]?(?: or later)?\}? of (?:'[^']*' \()?java\)?"),
            line(r"(?i)the requested compatibility level JAVA_(?P<java>[0-9]+) could not be set"),
            line(r"(?i)requires (?:running the server with )?java (?P<java>[0-9]{2}) or (?:above|newer|later|higher)"),
        ])
        .suspects([var("cls")])
        .fix(auto_java())
        .fix(install_java())
        .beats(&["missing-code", "exit-1", "fabric-wrong-version", "fabric-missing-dependency", "fabric-incompatible", "mixin-failed", "game-files-missing"]),
        Rule::new(
            "java-too-new",
            0.93,
            text!("crash.javaTooNew.title", "Java is too new for this version of the game"),
            text!("crash.javaTooNew.why", "Old versions of Minecraft and their mod loaders only work with an old Java, usually Java 8 or Java 17. A newer one was used."),
        )
        .any([
            line(r"AppClassLoader cannot be cast to (?:class )?java\.net\.URLClassLoader"),
            exm(r"IllegalArgumentException$", r"Unsupported class file major version [0-9]+"),
            line(r"Unsupported class file major version [0-9]+"),
            exm(r"NoSuchMethodError$|NoSuchFieldException$", r"sun\.security\.util\.ManifestEntryVerifier|^modifiers$"),
            exm(r"InaccessibleObjectException$", r"module java\.base does not"),
        ])
        .fix(auto_java())
        .beats(&["missing-code", "exit-1"]),
        Rule::new(
            "bad-jvm-option",
            0.96,
            text!("crash.badJvmOption.title", "Java does not understand one of the options"),
            text!("crash.badJvmOption.why", "The instance starts Java with a custom option that this Java version does not know: {option}. Options from the internet are often made for another version."),
        )
        .any([
            line(r"Unrecognized (?:VM )?option:? '?(?P<option>[^'\s]+)"),
            line(r"Improperly specified VM option '?(?P<option>[^'\s]+)"),
            line(r"VM option '(?P<option>[^']+)' is (?:experimental|diagnostic) and must be enabled"),
            line(r"Unexpected \+/- setting in VM option '(?P<option>[^']+)'"),
            line(r"(?P<option>-[A-Za-z:+]+\S*) is not a valid (?:option|size)"),
        ])
        .fix(reset_jvm())
        .beats(&["exit-1"]),
        Rule::new(
            "gc-conflict",
            0.97,
            text!("crash.gcConflict.title", "Two Java options fight each other"),
            text!("crash.gcConflict.why", "Java can only use one memory cleaner at a time, and the options of this instance ask for two."),
        )
        .any([line(r"Conflicting collector combinations in option list|Multiple (?:garbage collectors|GCs) selected")])
        .fix(reset_jvm())
        .beats(&["exit-1"]),
        Rule::new(
            "game-files-missing",
            0.9,
            text!("crash.gameFilesMissing.title", "Some game files are missing or damaged"),
            text!("crash.gameFilesMissing.why", "Java could not find the game itself. A download may have been cut off, or an antivirus removed a file."),
        )
        .any([
            line(r"Could not find or load main class"),
            line(r"Unable to access jarfile"),
            exm(r"ClassNotFoundException$|NoClassDefFoundError$", r"^net[./]minecraft[./]client[./]main[./]Main$|^cpw[./]mods[./]bootstraplauncher|^net[./]fabricmc[./]loader[./]impl[./]launch"),
        ])
        .fix(repair())
        .beats(&["missing-code", "exit-1"]),
    ]
}

fn dependencies() -> Vec<Rule> {
    vec![
        Rule::new(
            "fabric-missing-dependency",
            0.97,
            text!("crash.missingDependency.title", "{mod} needs {needs}"),
            text!("crash.missingDependency.why", "Some mods are built on top of other mods. {mod} cannot work without {needs}, and it is not installed."),
        )
        .any([
            line(r"[Mm]od '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ requires (?P<range>.+?) of (?:mod )?(?:'[^']*' \()?(?P<needs>[a-z][a-z0-9_-]*)\)?, which is missing"),
            line(r"Install (?P<needs>[a-z][a-z0-9_-]+), (?:any version|version .+)\."),
            // The language of the system decides which one Fabric speaks. This one is Spanish.
            line(r"mod '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ necesita (?P<range>.+?) de (?:el mod )?(?:'[^']*' \()?(?P<needs>[a-z][a-z0-9_-]*)\)?, que no tienes"),
            // It never translates this line.
            line(r"Fix: add \[add:(?P<needs>[a-z][a-z0-9_-]+) "),
            line(r"^\W*(?P<mod>[^'\[]{2,60}?) requires (?P<range>.+?) of (?P<needs>[a-z][a-z0-9_-]*), which is missing"),
        ])
        .suspects([var("modId")])
        .fix(install_dependency())
        .fix(disable_mod())
        .beats(&["fabric-incompatible", "quilt-error", "exit-1", "mod-startup"]),
        Rule::new(
            "wrong-minecraft-version",
            0.97,
            text!("crash.wrongMinecraft.title", "{mod} is made for another Minecraft version"),
            text!("crash.wrongMinecraft.why", "Every mod file is made for certain Minecraft versions. {mod} does not support the one of this instance. Look for the file made for your version."),
        )
        .any([
            line(r"[Mm]od '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ requires (?P<range>.+?) of (?:'[^']*' \()?minecraft\)?, but"),
            line(r"mod '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ necesita (?P<range>.+?) de (?:el mod )?(?:'[^']*' \()?minecraft\)?, pero"),
            line(r"Mod ID: 'minecraft', Requested by: '(?P<modId>[^']+)', Expected range: '(?P<range>[^']+)'"),
            line(r"Mod (?:§e)?(?P<modId>[a-z0-9_-]+)(?:§r)? requires (?:§6)?minecraft(?:§r)? (?:§o)?(?P<range>[^§]+)"),
            exm(r"WrongMinecraftVersionException$", r"(?P<modId>\S+)"),
        ])
        .suspects([var("modId")])
        .fix(FixTemplate {
            per_suspect: true,
            ..manual(
                "right-version",
                text!("crash.fix.rightVersion", "Get {mod} for your Minecraft version"),
                text!("crash.fix.rightVersion.detail", "Open the Content tab and choose another version of the mod. If there is none, the mod does not support your Minecraft yet."),
            )
        })
        .fix(disable_mod())
        .beats(&["fabric-incompatible", "fabric-wrong-version", "forge-dependency", "forge-wrong-version", "exit-1", "mixin-failed", "missing-code"]),
        Rule::new(
            "fabric-wrong-version",
            0.95,
            text!("crash.wrongDependency.title", "{mod} needs another version of {needs}"),
            text!("crash.wrongDependency.why", "{needs} is installed, but not a version that {mod} can use. It asks for {range}. Updating both mods normally fixes it."),
        )
        .any([
            line(r"[Mm]od '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ requires (?P<range>.+?) of (?:mod )?(?:'[^']*' \()?(?P<needs>[a-z][a-z0-9_-]*)\)?, but only the wrong version (?:is|are) present: (?P<have>[^!\s]+)"),
            line(r"^\W*(?P<mod>[^'\[]{2,60}?) requires (?P<range>.+?) of (?P<needs>[a-z][a-z0-9_-]*), but only the wrong version"),
            line(r"mod '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ necesita (?P<range>.+?) de (?:el mod )?(?:'[^']*' \()?(?P<needs>[a-z][a-z0-9_-]*)\)?, pero s.{1,2}lo tienes[^:]*: (?P<have>[^!\s]+)"),
        ])
        .suspects([var("modId"), var("needs")])
        .fix(install_dependency())
        .fix(update_mods())
        .fix(disable_mod())
        .beats(&["fabric-incompatible", "quilt-error", "exit-1"]),
        Rule::new(
            "mods-break-each-other",
            0.95,
            text!("crash.breaks.title", "{mod} and {other} do not work together"),
            text!("crash.breaks.why", "The author of one of these mods says that they cannot be used at the same time. Turn one off, or update both in case it was already fixed."),
        )
        .any([
            line(r"[Mm]od '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ (?:is incompatible with|breaks|conflicts with) .*?(?:mod )?'(?P<other>[^']+)' \((?P<otherId>[^)]+)\)"),
            line(r"[Mm]od '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ (?:is incompatible with|breaks) (?:any version|version .+?) of (?:mod )?(?P<otherId>(?P<other>[a-z][a-z0-9_-]*))"),
            line(r"mod '(?P<mod>[^']+)' \((?P<modId>[^)]+)\) \S+ no es compatible con .*?mod '(?P<other>[^']+)' \((?P<otherId>[^)]+)\)"),
            line(r"Mod (?:§e)?(?P<mod>(?P<modId>[a-z0-9_-]+))(?:§r)? is incompatible with (?:§6)?(?P<other>(?P<otherId>[a-z0-9_-]+))"),
        ])
        .suspects([var("modId"), var("otherId")])
        .fix(update_mods())
        .fix(disable_mod())
        .beats(&["fabric-incompatible", "exit-1"]),
        Rule::new(
            "fabric-incompatible",
            0.8,
            text!("crash.fabricIncompatible.title", "Some mods do not fit together"),
            text!("crash.fabricIncompatible.why", "The mod loader checked your mods before starting and found some that are missing, too old or do not get along. The lines below say which ones."),
        )
        .any([
            line(r"Incompatible mods? (?:found|set)!?|Some of your mods are incompatible with the game or each other"),
            ex(r"ModResolutionException$"),
        ])
        .suspects([Reported])
        .fix(update_mods())
        .fix(bisect())
        .beats(&["exit-1"]),
        Rule::new(
            "quilt-error",
            0.8,
            text!("crash.quilt.title", "Quilt could not load your mods"),
            text!("crash.quilt.why", "Quilt checks your mods before the game starts, and something did not fit. The lines below say what it found."),
        )
        .any([line(r"Unhandled solver failure|Quilt Loader: (?:Failed to load|Error)|ModSolvingError"), ex(r"^org\.quiltmc\..*(?:Error|Exception)$")])
        .suspects([Stack])
        .fix(update_mods())
        .fix(bisect())
        .beats(&["fabric-incompatible", "exit-1"]),
        Rule::new(
            "forge-dependency",
            0.96,
            text!("crash.missingDependency.title", "{mod} needs {needs}"),
            text!("crash.missingDependency.why", "Some mods are built on top of other mods. {mod} cannot work without {needs}, and it is not installed."),
        )
        .any([
            line(r"Mod ID: '(?P<needs>[^']+)', Requested by: '(?P<mod>(?P<modId>[^']+))', Expected range: '(?P<range>[^']+)', Actual version: '\[MISSING\]'"),
            line(r"Mod (?:§e)?(?P<mod>(?P<modId>[a-z0-9_-]+))(?:§r)? requires (?:§6)?(?P<needs>[a-z0-9_-]+)(?:§r)? .*(?i:not installed)"),
            line(r"MissingModsException: Mod (?P<modId>\S+) \((?P<mod>[^)]+)\) requires \[?(?P<needs>[A-Za-z0-9_-]+)"),
        ])
        .suspects([var("modId")])
        .fix(install_dependency())
        .fix(disable_mod())
        .beats(&["exit-1", "missing-code", "forge-wrong-version", "forge-mod-failed", "forge-dependencies"]),
        Rule::new(
            "forge-wrong-version",
            0.94,
            text!("crash.wrongDependency.title", "{mod} needs another version of {needs}"),
            text!("crash.wrongDependency.why", "{needs} is installed, but not a version that {mod} can use. It asks for {range}. Updating both mods normally fixes it."),
        )
        .any([
            line(r"Mod ID: '(?P<needs>[^']+)', Requested by: '(?P<mod>(?P<modId>[^']+))', Expected range: '(?P<range>[^']+)', Actual version: '(?P<have>[0-9][^']*)'"),
            line(r"Mod (?:§e)?(?P<mod>(?P<modId>[a-z0-9_-]+))(?:§r)? requires (?:§6)?(?P<needs>[a-z0-9_-]+)(?:§r)? (?:§o)?(?P<range>[^§]*[0-9][^§]*?)(?:§r)?(?:\W+Currently, .* is (?P<have>[0-9]\S*))?$"),
        ])
        .suspects([var("modId"), var("needs")])
        .fix(install_dependency())
        .fix(update_mods())
        .fix(disable_mod())
        .beats(&["exit-1", "missing-code", "forge-dependencies"]),
        Rule::new(
            "forge-dependencies",
            0.8,
            text!("crash.forgeDependencies.title", "Some mods need other mods that are missing"),
            text!("crash.forgeDependencies.why", "The mod loader stopped because at least one mod asks for another one that is missing or has the wrong version."),
        )
        .any([line(r"Missing or unsupported mandatory dependencies|MissingModsException")])
        .fix(update_mods())
        .beats(&["exit-1", "missing-code"]),
        Rule::new(
            "duplicate-mods",
            0.95,
            text!("crash.duplicate.title", "The same mod is installed twice"),
            text!("crash.duplicate.why", "There are two files of the same mod in the mods folder, and the loader does not know which one to use. Keep the newest and remove the other."),
        )
        .any([
            line(r"(?i)found (?:a )?duplicate mods?|duplicate mods found|DuplicateModsFoundException"),
            line(r"Mod ID: '?(?P<modId>[a-z0-9_-]+)'? from mod files: (?P<files>.+)"),
            line(r"(?i)duplicate versions for mod ID '(?P<modId>[^']+)'"),
        ])
        .suspects([var("modId")])
        .fix(manual(
            "remove-duplicate",
            text!("crash.fix.removeDuplicate", "Remove the older copy"),
            text!("crash.fix.removeDuplicate.detail", "Open the Content tab, sort by name, and look for a mod that appears twice."),
        ))
        .beats(&["exit-1", "module-conflict"]),
        Rule::new(
            "module-conflict",
            0.85,
            text!("crash.moduleConflict.title", "Two mods bring the same piece of code"),
            text!("crash.moduleConflict.why", "{a} and {b} both contain the same package, and Java does not allow that. One of them is probably out of date."),
        )
        .any([
            exm(r"ResolutionException$", r"Modules (?P<a>\S+) and (?P<b>\S+) export package (?P<package>\S+) to module"),
            line(r"ResolutionException: Modules (?P<a>\S+) and (?P<b>\S+) export package (?P<package>\S+) to module"),
        ])
        .suspects([var("a"), var("b")])
        .fix(update_mods())
        .fix(disable_mod())
        .beats(&["exit-1"]),
        Rule::new(
            "wrong-loader",
            0.94,
            text!("crash.wrongLoader.title", "A mod is made for another mod loader"),
            text!("crash.wrongLoader.why", "Fabric, Forge, NeoForge and Quilt are different systems, and a mod for one does not work on another: {file}. Look for the file made for your loader."),
        )
        .any([
            line(r"(?i)(?:mod )?file (?:§e)?(?P<file>[^§]+?\.jar)(?:§r)? is (?:a |an |for )?(?:§.)?(?P<other>fabric|quilt|minecraft forge|neoforge|forge|liteloader|bukkit)"),
            line(r"(?i)found [0-9]+ non-fabric mods?"),
            line(r"(?i)non-fabric mod jar[^A-Za-z0-9]+(?P<file>[^/\\]+\.jar)"),
        ])
        .suspects([var("file")])
        .fix(disable_mod())
        .beats(&["exit-1", "corrupt-mod"]),
        Rule::new(
            "missing-language",
            0.94,
            text!("crash.missingLanguage.title", "A mod needs a language library"),
            text!("crash.missingLanguage.why", "Some mods are written in Kotlin or Scala instead of Java and need a small helper mod to run: {needs}."),
        )
        .any([
            line(r"requires language provider (?P<needs>[a-z][a-z0-9_.]*)[:@]"),
            line(r"(?i)missing language (?:javafml|loader) ?(?P<needs>[a-z]+) version"),
            line(r"(?i)could not find (?:requested )?language adapter|no language adapter|LanguageAdapterException"),
            exm(r"NoClassDefFoundError$|ClassNotFoundException$", r"^kotlin[./]"),
        ])
        .suspects([Stack])
        .fix(install_dependency())
        .fix(manual(
            "install-kotlin",
            text!("crash.fix.installKotlin", "Install the Kotlin library for your loader"),
            text!("crash.fix.installKotlin.detail", "It is called Fabric Language Kotlin on Fabric and Quilt, and Kotlin for Forge on Forge and NeoForge."),
        ))
        .beats(&["missing-code", "exit-1", "forge-wrong-version", "forge-mod-failed"]),
        Rule::new(
            "optifine-conflict",
            0.9,
            text!("crash.optifine.title", "OptiFine does not work with {b}"),
            text!("crash.optifine.why", "OptiFine and {b} change the same parts of the game, so they cannot run together. Sodium with Iris gives you more speed and also runs shaders."),
        )
        .all([together(
            &["optifine", "optifabric"],
            &["sodium", "iris", "indium", "embeddium", "rubidium", "oculus", "canvas", "vulkanmod", "embeddiumplus"],
        )])
        .suspects([var("a"), var("b")])
        .fix(disable_mod())
        .beats(&["mixin-failed", "missing-code", "shader-error"]),
        Rule::new(
            "optifine-fabric",
            0.75,
            text!("crash.optifineCode.title", "OptiFine was involved in the crash"),
            text!("crash.optifineCode.why", "OptiFine replaces large parts of the game, and many mods do not expect that. Test without it first."),
        )
        .any([frame(r"\bnet\.optifine\.|optifabric"), line(r"(?i)optifabric.*(?:error|failed|incompatible)")])
        .fix(manual(
            "remove-optifine",
            text!("crash.fix.removeOptifine", "Try without OptiFine"),
            text!("crash.fix.removeOptifine.detail", "Turn OptiFine off and start the game again. Sodium and Iris are good replacements."),
        )),
        Rule::new(
            "iris-without-sodium",
            0.98,
            text!("crash.irisSodium.title", "Iris needs Sodium"),
            text!("crash.irisSodium.why", "Iris, the mod that runs shaders, is built on top of Sodium. Install the Sodium version that matches your Iris."),
        )
        .any([
            line(r"(?i)\(?iris\)? \S* ?requires .+ of (?:mod )?(?:'[^']*' \()?(?P<needs>sodium)\)?, (?:which is missing|but only)"),
            exm(r"NoClassDefFoundError$|ClassNotFoundException$", r"^(?:me[./]jellysquid[./]mods|net[./]caffeinemc)[./](?P<needs>sodium)[./]"),
        ])
        .suspects([var("needs")])
        .fix(install_dependency())
        .beats(&["fabric-missing-dependency", "fabric-wrong-version", "fabric-incompatible", "missing-code", "exit-1"]),
        Rule::new(
            "sodium-twins",
            0.9,
            text!("crash.sodiumTwins.title", "{a} and {b} are two versions of the same mod"),
            text!("crash.sodiumTwins.why", "Rubidium, Embeddium and Sodium all do the same job, and only one may be installed. Keep the one made for your loader and Minecraft version."),
        )
        .any([
            together(&["rubidium"], &["embeddium", "sodium"]),
            together(&["embeddium"], &["sodium", "rubidium"]),
            together(&["oculus"], &["iris"]),
        ])
        .suspects([var("a"), var("b")])
        .fix(disable_mod())
        .beats(&["duplicate-mods", "module-conflict", "mixin-failed"]),
    ]
}

fn mod_code() -> Vec<Rule> {
    vec![
        Rule::new(
            "mixin-failed",
            0.88,
            text!("crash.mixin.title", "{mod} could not change the game"),
            text!("crash.mixin.why", "Mods work by changing pieces of Minecraft. {mod} tried to change a piece that looks different from what it expected. The mod is for another version, or another mod changed the same piece first."),
        )
        .any([
            line(&format!(r"Mixin apply (?:for mod (?:[a-z0-9_-]+) )?failed {MIXIN_CONFIG}")),
            exm(r"MixinApplyError$|MixinTransformerError$|InvalidMixinException$|InvalidInjectionException$|InjectionError$", &format!(r"\[?{MIXIN_CONFIG}")),
            line(&format!(r"(?i)(?:critical injection failure|FAILED during (?:APPLY|PREPARE|PREINJECT)|invalid ?(?:mixin|injection)exception).*?{MIXIN_CONFIG}")),
            line(&format!(r"Mixin \[{MIXIN_CONFIG}.*\] (?:from phase|FAILED)")),
            ex(r"^org\.spongepowered\.asm\.mixin\..*(?:Error|Exception)$"),
        ])
        .suspects([var("modId"), var("config"), Reported])
        .fix(update_mods())
        .fix(disable_mod())
        .fix(bisect())
        .beats(&["missing-code", "exit-1", "server-tick", "mod-startup"]),
        Rule::new(
            "mod-startup",
            0.9,
            text!("crash.entrypoint.title", "{mod} failed while starting"),
            text!("crash.entrypoint.why", "Every mod gets a moment to prepare itself when the game starts. {mod} had an error in that moment, so the game could not go on."),
        )
        .any([
            line(r"Could not execute entrypoint stage '[a-z_]+' due to errors, provided by '(?P<modId>[^']+)'"),
            exm(r"RuntimeException$|EntrypointException$", r"provided by '(?P<modId>[^']+)'"),
        ])
        .suspects([var("modId")])
        .fix(update_mods())
        .fix(disable_mod())
        .fix(bisect())
        .beats(&["exit-1"]),
        Rule::new(
            "forge-mod-failed",
            0.9,
            text!("crash.entrypoint.title", "{mod} failed while starting"),
            text!("crash.entrypoint.why", "Every mod gets a moment to prepare itself when the game starts. {mod} had an error in that moment, so the game could not go on."),
        )
        .any([
            line(r"Failed to create mod instance\. ModID: (?P<modId>[a-z0-9_-]+)"),
            line(r"^\W*(?P<mod>[^(]{2,60}?) \((?P<modId>[a-z0-9_-]+)\) (?:has failed to load correctly|encountered an error during)"),
            line(r"Caught exception during event .* dispatch for modid (?P<modId>[a-z0-9_-]+)"),
            line(r"Loading errors encountered.*?(?P<mod>[A-Z][^(\]]*) \((?P<modId>[a-z0-9_-]+)\)"),
        ])
        .suspects([var("modId"), Stack])
        .fix(update_mods())
        .fix(disable_mod())
        .fix(bisect())
        .beats(&["exit-1"]),
        Rule::new(
            "client-mod-on-server",
            0.92,
            text!("crash.wrongSide.title", "A mod for the game was put on a server"),
            text!("crash.wrongSide.why", "Some mods only make sense on the player's computer, like minimaps or shaders. A server has no screen, so it cannot run them."),
        )
        .any([line(r"Attempted to load class (?P<cls>\S+) for invalid dist DEDICATED_SERVER"), line(r"Cannot load class (?P<cls>\S+) in environment type SERVER")])
        .suspects([Stack, var("cls")])
        .fix(disable_mod())
        .beats(&["missing-code", "exit-1"]),
        Rule::new(
            "missing-code",
            0.75,
            text!("crash.missingCode.title", "Two mods, or a mod and the game, do not match"),
            text!("crash.missingCode.why", "A mod looked for a piece of code that is not there. That happens when it was made for another version of Minecraft or of a library mod."),
        )
        .any([ex(r"^java\.lang\.(?:NoSuchMethodError|NoSuchFieldError|NoClassDefFoundError|ClassNotFoundException|AbstractMethodError|IncompatibleClassChangeError|IllegalAccessError|VerifyError|BootstrapMethodError)$")])
        .suspects([Stack, Reported])
        .fix(update_mods())
        .fix(disable_mod())
        .fix(bisect())
        .beats(&["exit-1", "server-tick"]),
        Rule::new(
            "stack-overflow",
            0.8,
            text!("crash.stackOverflow.title", "A mod got stuck in a loop"),
            text!("crash.stackOverflow.why", "A piece of code kept calling itself until Java stopped it. Usually two mods are answering each other forever."),
        )
        .any([ex(r"^java\.lang\.StackOverflowError$")])
        .suspects([Stack, Reported])
        .fix(update_mods())
        .fix(disable_mod())
        .fix(bisect())
        .beats(&["server-tick"]),
        Rule::new(
            "concurrent-change",
            0.55,
            text!("crash.concurrent.title", "Two things changed the same list at once"),
            text!("crash.concurrent.why", "The game or a mod was reading a list while something else was changing it. It can happen by bad luck. If it repeats, a mod is to blame."),
        )
        .any([ex(r"ConcurrentModificationException$")])
        .suspects([Stack, Reported])
        .fix(manual(
            "try-again",
            text!("crash.fix.tryAgain", "Just try again"),
            text!("crash.fix.tryAgain.detail", "Start the game once more. If it crashes in the same place, use the other options."),
        ))
        .fix(bisect()),
        Rule::new(
            "ticking-entity",
            0.9,
            text!("crash.tickingEntity.title", "A creature or object broke the game: {entity}"),
            text!("crash.tickingEntity.why", "The game was moving {entity} at position {pos} when something went wrong. It will happen again each time that area loads, until the thing is gone or the mod is fixed."),
        )
        .all([line(r"Description: (?:Ticking entity|Ticking passenger|Colliding entity with block|Ticking player)")])
        .any([
            line(r"Description: (?:Ticking entity|Ticking passenger|Colliding entity with block|Ticking player)"),
            line(r"^\s*Entity Type: (?P<entity>[^\s(]+)(?: \((?P<cls>[^)]+)\))?"),
            line(r"^\s*Entity's Exact location: (?P<pos>[-0-9., ]+)"),
        ])
        .suspects([var("cls"), Reported, Stack])
        .fix(restore_backup())
        .fix(update_mods())
        .fix(disable_mod())
        .beats(&["missing-code", "server-tick"]),
        Rule::new(
            "ticking-block-entity",
            0.9,
            text!("crash.tickingBlock.title", "A block broke the game: {block}"),
            text!("crash.tickingBlock.why", "The game was running the block {block} at position {pos} when something went wrong. It will happen again each time that area loads, until the block is gone or the mod is fixed."),
        )
        .all([line(r"Description: Ticking (?:block|tile) entity")])
        .any([
            line(r"Description: Ticking (?:block|tile) entity"),
            line(r"^\s*Name: (?P<block>\S+:\S+) // (?P<cls>\S+)"),
            line(r"^\s*Block location: World: \((?P<pos>[-0-9, ]+)\)"),
        ])
        .suspects([var("cls"), var("block"), Reported, Stack])
        .fix(restore_backup())
        .fix(update_mods())
        .fix(disable_mod())
        .beats(&["missing-code", "server-tick"]),
        Rule::new(
            "server-tick",
            0.6,
            text!("crash.serverTick.title", "The world stopped while running"),
            text!("crash.serverTick.why", "Even when you play alone, the game runs a small hidden server for your world. Something in it failed, most often because of a mod."),
        )
        .any([line(r"Description: Exception (?:in server tick loop|ticking world|generating new chunk)")])
        .suspects([Reported, Stack])
        .fix(update_mods())
        .fix(disable_mod())
        .fix(bisect()),
        Rule::new(
            "watchdog",
            0.92,
            text!("crash.watchdog.title", "The world froze for too long"),
            text!("crash.watchdog.why", "One step of the world must take less than a blink, but this one took {seconds} seconds, so the game thought it was stuck and stopped it. Very big farms, slow disks or a mod in a loop cause this."),
        )
        .any([line(r"(?i)a single server tick took (?P<seconds>[0-9.,]+) seconds"), line(r"Description: Watching Server"), ex(r"ServerWatchdog|ServerHangWatchdog")])
        .suspects([Stack, Reported])
        .fix(manual(
            "lighter-world",
            text!("crash.fix.lighterWorld", "Make the world lighter"),
            text!("crash.fix.lighterWorld.detail", "Lower the simulation distance and turn off very large machines or farms."),
        ))
        .fix(bisect())
        .beats(&["server-tick"]),
        Rule::new(
            "manual-crash",
            0.99,
            text!("crash.manual.title", "You made the game crash on purpose"),
            text!("crash.manual.why", "Holding F3 and C for ten seconds makes the game crash to create a report. Nothing is broken."),
        )
        .any([line(r"Manually triggered debug crash")])
        .beats(&["exit-1", "server-tick"]),
    ]
}

fn worlds() -> Vec<Rule> {
    vec![
        Rule::new(
            "corrupt-level",
            0.93,
            text!("crash.corruptLevel.title", "The world's main file is damaged"),
            text!("crash.corruptLevel.why", "The file level.dat holds the name, the seed and the rules of the world, and it cannot be read. This happens when the computer turns off while saving. Minecraft keeps an older copy next to it."),
        )
        .any([
            line(r"Failed to (?:load|read) (?:world data|level data|level \S+ data)"),
            line(r"(?i)exception (?:reading|loading) .*(?P<world>[^/\\]+)[/\\]level\.dat"),
            line(r"World files may be corrupted"),
            line(r"(?i)level\.dat.*(?:EOFException|ZipException|not in gzip|corrupt)"),
        ])
        .fix(repair_world("level_from_old"))
        .fix(restore_backup())
        .beats(&["corrupt-chunk", "corrupt-mod"]),
        Rule::new(
            "corrupt-chunk",
            0.88,
            text!("crash.corruptChunk.title", "A piece of the world is damaged"),
            text!("crash.corruptChunk.why", "Worlds are saved in square pieces called chunks, and at least one of them cannot be read. This happens when the game or the computer stops while saving."),
        )
        .any([
            line(r"(?:Failed to (?:read|load)|Couldn't load|Could not (?:read|load)) chunk ?(?P<pos>\[?-?[0-9]+, ?-?[0-9]+)?"),
            line(r"Chunk (?:found in invalid location|file at .* is (?:missing level data|in the wrong location))"),
            line(r"(?i)region file .*(?:truncated|corrupt|invalid)|corrupt(?:ed)? (?:chunk|region)"),
            line(r"r\.-?[0-9]+\.-?[0-9]+\.mca.*(?:Exception|truncated|invalid)"),
        ])
        .fix(repair_world("drop_damaged_chunks"))
        .fix(restore_backup()),
        Rule::new(
            "world-locked",
            0.93,
            text!("crash.worldLocked.title", "The world is already open"),
            text!("crash.worldLocked.why", "Another game window or a server is using this world, and only one may use it at a time."),
        )
        .any([line(r"already locked \(possibly by other Minecraft instance"), line(r"Failed to (?:check session lock|obtain session lock)"), ex(r"DirectoryLock\$LockException|SessionLockException")])
        .fix(manual(
            "close-other-game",
            text!("crash.fix.closeOtherGame", "Close the other game window"),
            text!("crash.fix.closeOtherGame.detail", "If you see none, restart the computer: an old copy of the game may still be running where you cannot see it."),
        ))
        .beats(&["file-locked", "access-denied"]),
        Rule::new(
            "datapack-registry",
            0.88,
            text!("crash.registry.title", "A data pack or a mod has broken world data"),
            text!("crash.registry.why", "Biomes, recipes and structures are described in small files. Some of them are wrong or point to things that do not exist, so the world cannot load."),
        )
        .any([
            line(r"(?i)failed to load (?:datapacks|registries)|errors in registry loading|registry loading errors|unbound values in registry"),
            line(r"Feature order cycle found|Error(?:s)? in currently selected datapacks prevented the world from loading"),
        ])
        .suspects([Reported])
        .fix(manual(
            "remove-datapacks",
            text!("crash.fix.removeDatapacks", "Take out the newest data packs"),
            text!("crash.fix.removeDatapacks.detail", "Data packs live inside the world, in the folder called datapacks. Take out the ones you added last."),
        ))
        .fix(bisect())
        .beats(&["exit-1"]),
    ]
}

fn files() -> Vec<Rule> {
    vec![
        Rule::new(
            "corrupt-mod",
            0.92,
            text!("crash.corruptMod.title", "A mod file is damaged: {file}"),
            text!("crash.corruptMod.why", "The file did not download completely or was changed, so Java cannot open it. Download the mod again."),
        )
        .any([
            line(r"(?P<file>[A-Za-z0-9_.+\-\[\]() ]+\.jar)\b.*(?:zip END header not found|error in opening zip file|zip file is empty|invalid (?:CEN|LOC|END) header|not a valid mod file)"),
            line(r"(?i)(?:invalid or corrupt jarfile|(?:error (?:reading|opening)|failed to (?:open|read|scan)) .*?)(?P<file>[A-Za-z0-9_.+\-\[\]()]+\.jar)"),
            ex(r"^java\.util\.zip\.ZipException$"),
            line(r"zip END header not found|error in opening zip file|zip file is empty"),
        ])
        .suspects([var("file")])
        .fix(FixTemplate {
            per_suspect: true,
            ..manual(
                "reinstall-mod",
                text!("crash.fix.reinstallMod", "Download {mod} again"),
                text!("crash.fix.reinstallMod.detail", "Remove the mod in the Content tab and install it again."),
            )
        })
        .fix(disable_mod())
        .fix(repair())
        .beats(&["exit-1"]),
        Rule::new(
            "corrupt-config",
            0.93,
            text!("crash.corruptConfig.title", "A settings file of a mod is damaged"),
            text!("crash.corruptConfig.why", "The file {file} has a mistake inside or is empty, often because the computer turned off while it was being saved. Without it, the mod makes a new one."),
        )
        .any([
            line(r"Failed loading config file (?P<file>\S+) of type \S+ for modid (?P<modId>[a-z0-9_-]+)"),
            ex(r"^com\.electronwill\.nightconfig\.core\.io\.(?:ParsingException|WritingException)$"),
            line(r"com\.electronwill\.nightconfig\.core\.io\.ParsingException"),
            line(r"(?i)(?:failed|unable) to (?:parse|read|load) (?:the )?config(?:uration)?(?: file)?:? ?(?P<file>\S+\.(?:toml|json5?|cfg|properties|ya?ml))"),
        ])
        .suspects([var("modId"), Stack])
        .fix(manual(
            "delete-config",
            text!("crash.fix.deleteConfig", "Delete that settings file"),
            text!("crash.fix.deleteConfig.detail", "It is inside the folder called config: {file}. The settings of that mod go back to normal; your worlds stay the same."),
        ))
        .beats(&["exit-1", "forge-mod-failed"]),
        Rule::new(
            "disk-full",
            0.96,
            text!("crash.diskFull.title", "The disk is full"),
            text!("crash.diskFull.why", "The game could not save a file because there is no space left. Free some space before playing again, or your world could be damaged."),
        )
        .any([line(r"(?i)no space left on device|not enough space on the disk|disk (?:is )?full|disk quota exceeded")])
        .fix(manual(
            "free-space",
            text!("crash.fix.freeSpace", "Free some disk space"),
            text!("crash.fix.freeSpace.detail", "Empty the recycle bin and remove games or videos that you do not use. Leave at least 5 GB free."),
        ))
        .beats(&["corrupt-chunk", "corrupt-level", "exit-1", "access-denied"]),
        Rule::new(
            "file-locked",
            0.85,
            text!("crash.fileLocked.title", "Another program is using a game file"),
            text!("crash.fileLocked.why", "The game tried to change a file that another program had open. It can be a second copy of the game, an antivirus or a backup program."),
        )
        .any([line(r"(?i)being used by another process|used by another program")])
        .fix(restart_pc())
        .fix(close_programs())
        .beats(&["exit-1", "access-denied"]),
        Rule::new(
            "access-denied",
            0.8,
            text!("crash.accessDenied.title", "The game may not write to a file"),
            text!("crash.accessDenied.why", "The system did not let the game open or change a file. The antivirus, a protected folder or a file marked as read-only can cause this."),
        )
        .any([
            exm(r"AccessDeniedException$", r"(?P<file>.+)"),
            line(r"(?i)\(access is denied\)|\(permission denied\)|AccessDeniedException: (?P<file>.+)"),
        ])
        .fix(manual(
            "allow-folder",
            text!("crash.fix.allowFolder", "Allow the game in your antivirus"),
            text!("crash.fix.allowFolder.detail", "In Windows Security, look for Ransomware protection and allow Java, or move the instances to a normal folder."),
        ))
        .beats(&["exit-1"]),
        Rule::new(
            "path-characters",
            0.85,
            text!("crash.path.title", "The folder has a name that the game cannot read"),
            text!("crash.path.why", "Some mods and old versions fail when a folder in the path has symbols such as ! or letters with accents."),
        )
        .any([
            ex(r"^java\.nio\.file\.InvalidPathException$"),
            line(r"Malformed input or input contains unmappable characters|Illegal char <[^>]+> at index"),
        ])
        .fix(manual(
            "move-instances",
            text!("crash.fix.moveInstances", "Move the instances folder"),
            text!("crash.fix.moveInstances.detail", "In Settings, choose a simple folder such as C:\\Games\\Pumice, without accents or symbols."),
        ))
        .beats(&["exit-1"]),
        Rule::new(
            "missing-natives",
            0.88,
            text!("crash.natives.title", "A system library of the game is missing"),
            text!("crash.natives.why", "Minecraft uses some files made for your exact system to draw and play sound. One is missing or does not fit your computer: {lib}."),
        )
        .any([
            exm(r"UnsatisfiedLinkError$", r"(?P<lib>.+)"),
            line(r"Failed to locate library: (?P<lib>\S+)"),
            line(r"UnsatisfiedLinkError: (?P<lib>.+)"),
        ])
        .fix(repair())
        .fix(auto_java())
        .beats(&["exit-1", "missing-code"]),
        Rule::new(
            "apple-silicon",
            0.93,
            text!("crash.appleSilicon.title", "This version is not ready for Macs with Apple chips"),
            text!("crash.appleSilicon.why", "New Macs have a different kind of processor. Old Minecraft versions bring files for Intel Macs, which only work with an Intel version of Java."),
        )
        .any([
            line(r"(?i)incompatible architecture|wrong architecture|have 'x86_64', need 'arm64|have \(?x86_64\)?, need \(?arm64"),
            line(r"GLFW may only be used on the main thread"),
        ])
        .fix(repair())
        .fix(auto_java())
        .beats(&["missing-natives", "exit-1", "gl-unsupported"]),
        Rule::new(
            "audio",
            0.7,
            text!("crash.audio.title", "The sound system failed"),
            text!("crash.audio.why", "The game could not use your speakers or headphones. Bluetooth headphones and virtual sound cards sometimes cause this."),
        )
        .any([
            frame(r"\borg\.lwjgl\.openal\.|SoundEngine|\bpaulscode\."),
            line(r"(?i)failed to open OpenAL device|UnsatisfiedLinkError.*openal|# C +\[(?:OpenAL|soft_oal|libopenal)"),
        ])
        .fix(manual(
            "change-audio",
            text!("crash.fix.changeAudio", "Choose another sound device"),
            text!("crash.fix.changeAudio.detail", "Unplug or switch off headphones, choose your speakers in the system and start again."),
        ))
        .fix(repair())
        .beats(&["missing-natives", "native-crash"]),
    ]
}

fn graphics() -> Vec<Rule> {
    vec![
        Rule::new(
            "driver-intel",
            0.95,
            text!("crash.driverIntel.title", "The Intel graphics driver crashed"),
            text!("crash.driverIntel.why", "The driver is the program that lets the game draw on the screen. The one from Intel failed inside {lib}. A new driver normally fixes it. If the computer also has an NVIDIA or AMD card, make the game use that one."),
        )
        .any([line(r"^# +C +\[(?P<lib>ig[a-z0-9]*(?:icd|umd|vk|xelp|gc)[a-z0-9]*\.dll)"), line(r"^# +C +\[(?P<lib>(?:i965|iris|crocus)_dri\.so)")])
        .fix(update_driver(INTEL))
        .fix(close_overlays())
        .beats(&["native-crash", "exit-access-violation", "overlay-present", "gl-unsupported"]),
        Rule::new(
            "driver-nvidia",
            0.93,
            text!("crash.driverNvidia.title", "The NVIDIA graphics driver crashed"),
            text!("crash.driverNvidia.why", "The driver is the program that lets the game draw on the screen. The one from NVIDIA failed inside {lib}. Update it, and turn off overlays and overclocking."),
        )
        .any([line(r"^# +C +\[(?P<lib>(?:nvogl|nvwgf|nvoglv|nvvkscv|libnvidia|libGLX_nvidia)[A-Za-z0-9_.\-]*)")])
        .fix(update_driver(NVIDIA))
        .fix(close_overlays())
        .beats(&["native-crash", "exit-access-violation", "overlay-present"]),
        Rule::new(
            "driver-amd",
            0.93,
            text!("crash.driverAmd.title", "The AMD graphics driver crashed"),
            text!("crash.driverAmd.why", "The driver is the program that lets the game draw on the screen. The one from AMD failed inside {lib}. Update it, and turn off overlays and overclocking."),
        )
        .any([line(r"^# +C +\[(?P<lib>(?:atio|atig|aticf|atidx|amdvlk|amdxc|amdxx|amdocl|radeonsi|libvulkan_radeon)[A-Za-z0-9_.\-]*)")])
        .fix(update_driver(AMD))
        .fix(close_overlays())
        .beats(&["native-crash", "exit-access-violation", "overlay-present"]),
        Rule::new(
            "gl-too-old",
            0.93,
            text!("crash.glOld.title", "Your graphics card or its driver is too old for this version"),
            text!("crash.glOld.why", "Minecraft asks the graphics card for a certain OpenGL version and it does not have it. A newer driver may add it. If not, this Minecraft version does not work on this card."),
        )
        .any([
            line(r"GLFW error 65543"),
            line(r"(?i)requested OpenGL version [0-9.]+, got version"),
            line(r"Failed to create OpenGL [0-9.]+ context, got OpenGL (?P<have>[0-9.]+)"),
            line(r"(?i)(?:driver|gpu|card) does not support OpenGL [0-9.]+|requires (?:at least )?OpenGL [0-9.]+"),
        ])
        .fix(update_driver("https://www.intel.com/content/www/us/en/support/detect.html"))
        .fix(manual(
            "older-version",
            text!("crash.fix.olderVersion", "Play an older Minecraft version"),
            text!("crash.fix.olderVersion.detail", "Version 1.16.5 and older ask for much less from the graphics card."),
        ))
        .beats(&["gl-unsupported", "exit-1"]),
        Rule::new(
            "gl-unsupported",
            0.93,
            text!("crash.glMissing.title", "The game could not use the graphics card"),
            text!("crash.glMissing.why", "There is no working driver for your graphics card, only the basic one that comes with the system. This is common on a freshly installed computer or over remote desktop."),
        )
        .any([
            line(r"(?i)pixel format not accelerated|GLFW error 65542|driver does not appear to support OpenGL"),
            line(r"Failed to create (?:window|the GLFW window)|GLFW error 6554[4-9]"),
            line(r"(?i)no OpenGL context found|Could not create context"),
        ])
        .fix(update_driver("https://www.intel.com/content/www/us/en/support/detect.html"))
        .fix(manual(
            "no-remote",
            text!("crash.fix.noRemote", "Do not use remote desktop"),
            text!("crash.fix.noRemote.detail", "If you are controlling this computer from another one, start the game directly on it."),
        ))
        .beats(&["exit-1"]),
        Rule::new(
            "vulkan-lost",
            0.93,
            text!("crash.vulkanLost.title", "The graphics card stopped answering"),
            text!("crash.vulkanLost.why", "New Minecraft versions can draw with Vulkan. The card hung or was reset in the middle of a picture. Driver errors, too much heat and overclocking cause this. The game can also draw with OpenGL, the older way."),
        )
        .any([line(r"VK_ERROR_DEVICE_LOST"), line(r"(?i)vulkan.*device (?:was )?lost")])
        .fix(manual(
            "use-opengl",
            text!("crash.fix.useOpengl", "Draw with OpenGL"),
            text!("crash.fix.useOpengl.detail", "In the video settings of the game, set the graphics API to OpenGL."),
        ))
        .fix(update_driver(NVIDIA))
        .fix(close_overlays())
        .beats(&["native-crash", "exit-1"]),
        Rule::new(
            "vulkan-missing",
            0.9,
            text!("crash.vulkanMissing.title", "No way to draw the game was found"),
            text!("crash.vulkanMissing.why", "The game tried Vulkan and OpenGL and your graphics driver supports neither well enough. Update the driver."),
        )
        .any([
            line(r"No supported graphics backend was found"),
            line(r"Vulkan is not supported: |Vulkan loader library is missing|No Vulkan capable devices|VK_ERROR_INCOMPATIBLE_DRIVER"),
        ])
        .none([line(r"Using graphics backend \S+, using drivers")])
        .fix(update_driver("https://www.intel.com/content/www/us/en/support/detect.html"))
        .beats(&["exit-1"]),
        Rule::new(
            "gpu-memory",
            0.9,
            text!("crash.gpuMemory.title", "The graphics card ran out of memory"),
            text!("crash.gpuMemory.why", "Graphics cards have their own memory for textures. Very detailed texture packs, shaders and a high render distance filled it."),
        )
        .any([line(r"VK_ERROR_OUT_OF_DEVICE_MEMORY|GL_OUT_OF_MEMORY|(?:OpenGL|GL) error:? ?(?:0x505|1285)|Unable to fit: .* - size: ")])
        .fix(manual(
            "smaller-textures",
            text!("crash.fix.smallerTextures", "Use smaller textures"),
            text!("crash.fix.smallerTextures.detail", "Choose a texture pack of 64x or less, lower the render distance and turn shaders off."),
        )),
        Rule::new(
            "shader-error",
            0.85,
            text!("crash.shader.title", "A shader did not work"),
            text!("crash.shader.why", "Shaders are small programs that run on the graphics card. One of them has an error or does not support your card or your Minecraft version."),
        )
        .any([
            ex(r"ShaderCompileException$|ShaderCompileError"),
            line(r"(?i)shader compilation failed|failed to compile (?:shader|program)|couldn't compile (?:vertex|fragment|geometry|compute) (?:shader|program)|failed to load required shader programs|invalid shaders/"),
        ])
        .suspects([Stack])
        .fix(manual(
            "no-shaders",
            text!("crash.fix.noShaders", "Turn shaders off"),
            text!("crash.fix.noShaders.detail", "Turn off the shader pack, and also the texture packs that change shaders. Then try another version of the shader."),
        ))
        .fix(update_mods()),
        Rule::new(
            "overlay-crash",
            0.95,
            text!("crash.overlay.title", "A recording or overlay program crashed the game"),
            text!("crash.overlay.why", "Programs that draw on top of the game, such as counters, chats or recorders, get inside it. This time the error happened in one of them: {lib}."),
        )
        .any([line(r"(?i)^# +C +\[(?P<lib>(?:RTSS|RTSSHooks|DiscordHook|medal|graphics-hook|obs-|nahimic|bdcam|BandicamHook|MSIAfterburner|owclient|overwolf|SS2|GameOverlayRenderer|Mirillis|fraps|xsplit)[A-Za-z0-9_.\-]*)")])
        .fix(close_overlays())
        .beats(&["native-crash", "exit-access-violation", "overlay-present"]),
        Rule::new(
            "overlay-present",
            0.45,
            text!("crash.overlayPresent.title", "An overlay program was inside the game"),
            text!("crash.overlayPresent.why", "{lib} was loaded in the game when it crashed. These programs often cause crashes like this one, although it is not certain."),
        )
        .all([line(r"(?i)[\\/](?P<lib>(?:RTSSHooks|DiscordHook|medal-hook|graphics-hook|NahimicOSD|BandicamHook|bdcam|owclient)[A-Za-z0-9_\-]*\.dll)")])
        .any([line(r"EXCEPTION_ACCESS_VIOLATION|SIGSEGV")])
        .fix(close_overlays()),
        Rule::new(
            "native-crash",
            0.6,
            text!("crash.native.title", "The game stopped outside of Java"),
            text!("crash.native.why", "The error was not in the game's own code but in a system file, most often the graphics driver: {lib}."),
        )
        .any([line(r"^# +(?:EXCEPTION_[A-Z_]+|SIG[A-Z]+)"), line(r"^# +C +\[(?P<lib>[^\]+]+)")])
        .fix(manual(
            "driver-any",
            text!("crash.fix.driverAny", "Update the graphics driver"),
            text!("crash.fix.driverAny.detail", "Get it from the page of your card's maker: NVIDIA, AMD or Intel."),
        ))
        .fix(close_overlays())
        .fix(auto_java())
        .beats(&["exit-access-violation", "exit-1", "exit-stack-buffer"]),
    ]
}

fn process() -> Vec<Rule> {
    vec![
        Rule::new(
            "killed-by-user",
            0.98,
            text!("crash.killed.title", "You stopped the game"),
            text!("crash.killed.why", "The game was closed from the launcher. Nothing is broken. If it was frozen, look at the other results."),
        )
        .all([Cond::Killed])
        .beats(&["exit-1", "exit-137", "exit-143", "exit-130", "exit-hang", "exit-access-violation"]),
        Rule::new(
            "exit-access-violation",
            0.55,
            text!("crash.exitAv.title", "The game closed because of a memory access error"),
            text!("crash.exitAv.why", "Windows closed the game because something touched memory that was not its own. Most often it is the graphics driver, an overlay program or an overclocked computer."),
        )
        .any([code(&[-1073741819])])
        .fix(manual(
            "driver-any",
            text!("crash.fix.driverAny", "Update the graphics driver"),
            text!("crash.fix.driverAny.detail", "Get it from the page of your card's maker: NVIDIA, AMD or Intel."),
        ))
        .fix(close_overlays()),
        Rule::new(
            "exit-stack-buffer",
            0.6,
            text!("crash.exitDriver.title", "The graphics driver or an overlay closed the game"),
            text!("crash.exitDriver.why", "Windows stopped the game to protect the computer (code -1073740791). In Minecraft this nearly always comes from the graphics driver or a program that draws on top of the game."),
        )
        .any([code(&[-1073740791, -1073740940])])
        .fix(manual(
            "driver-any",
            text!("crash.fix.driverAny", "Update the graphics driver"),
            text!("crash.fix.driverAny.detail", "Get it from the page of your card's maker: NVIDIA, AMD or Intel."),
        ))
        .fix(close_overlays()),
        Rule::new(
            "exit-hang",
            0.75,
            text!("crash.exitHang.title", "The game froze and Windows closed it"),
            text!("crash.exitHang.why", "The window did not answer for a while, so Windows, or someone who clicked on Close, ended it. A lack of memory makes the game freeze like this."),
        )
        .any([code(&[-805306369])])
        .fix(more_memory())
        .fix(close_programs()),
        Rule::new(
            "exit-missing-dll",
            0.8,
            text!("crash.exitDll.title", "Windows is missing a file that Java needs"),
            text!("crash.exitDll.why", "Java could not start because a system library is missing. Another copy of Java normally solves it."),
        )
        .any([code(&[-1073741515, -1073741701])])
        .fix(auto_java())
        .fix(repair())
        .beats(&["exit-1"]),
        Rule::new(
            "exit-137",
            0.75,
            text!("crash.exit137.title", "The system closed the game, probably to save memory"),
            text!("crash.exit137.why", "When Linux or macOS runs out of memory, it closes the biggest program, and that was the game."),
        )
        .any([code(&[137, -9])])
        .fix(less_memory())
        .fix(close_programs()),
        Rule::new(
            "exit-143",
            0.7,
            text!("crash.exit143.title", "Another program asked the game to close"),
            text!("crash.exit143.why", "The game did not fail. The system or another program told it to stop, for example when the computer was shutting down."),
        )
        .any([code(&[143, -15])]),
        Rule::new(
            "exit-130",
            0.75,
            text!("crash.exit130.title", "The game was interrupted from the keyboard"),
            text!("crash.exit130.why", "Someone pressed Ctrl and C in the window where the game was started. Nothing is broken."),
        )
        .any([code(&[130, -2, -1073741510])]),
        Rule::new(
            "exit-1",
            0.35,
            text!("crash.exit1.title", "The game closed without saying why"),
            text!("crash.exit1.why", "There is no crash report and the log has no clear error. A mod that fails very early, damaged files or a wrong Java can cause this."),
        )
        .all([Cond::NoTrace])
        .any([code(&[1, -1, 255])])
        .fix(repair())
        .fix(auto_java())
        .fix(bisect()),
    ]
}

fn network() -> Vec<Rule> {
    vec![
        Rule::new(
            "port-in-use",
            0.95,
            text!("crash.port.title", "Something is already using that port"),
            text!("crash.port.why", "A server listens on a number called a port. Another server, or an old copy of this one, is already using it."),
        )
        .any([line(r"FAILED TO BIND TO PORT|(?i:address already in use)"), ex(r"^java\.net\.BindException$")])
        .fix(manual(
            "other-port",
            text!("crash.fix.otherPort", "Close the other server or change the port"),
            text!("crash.fix.otherPort.detail", "Close the other server. If you cannot find it, choose another port, for example 25566."),
        ))
        .beats(&["exit-1"]),
        Rule::new(
            "bad-session",
            0.75,
            text!("crash.session.title", "Your account needs to sign in again"),
            text!("crash.session.why", "Minecraft checks your account when you join a server, and this time the check failed. Signing in again in the launcher fixes it."),
        )
        // Exceptions of authlib say nothing: every start with an offline account logs some.
        .any([line(r"(?i)failed to (?:log ?in|authenticate): |invalid session|Failed to verify username|not authenticated with minecraft")])
        .fix(manual(
            "sign-in",
            text!("crash.fix.signIn", "Sign in again"),
            text!("crash.fix.signIn.detail", "Open Accounts in the launcher, sign in again and restart the game."),
        )),
        Rule::new(
            "server-mods-differ",
            0.85,
            text!("crash.serverMods.title", "The server has other mods than you"),
            text!("crash.serverMods.why", "To play on a server with mods, you need the same mods with the same versions. Ask the owner which pack or list of mods the server uses."),
        )
        .any([
            line(r"(?i)mismatched mod channel list|incompatible (?:fml )?modded server|mod rejections|client is missing mods?|server (?:is missing|has) mods that (?:you|require)"),
            line(r"(?i)registry entries that are unknown to this client|channels? .* rejected (?:by|their version)|Incompatible client! Please"),
            line(r"This server requires .*(?:Fabric|Forge|NeoForge|Quilt)"),
        ])
        .fix(manual(
            "match-server",
            text!("crash.fix.matchServer", "Use the same mods as the server"),
            text!("crash.fix.matchServer.detail", "Install the modpack that the server recommends in a new instance."),
        )),
    ]
}
