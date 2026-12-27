//! The result of an installation: everything a launch needs, resolved once and stored next to the
//! instance. A launch reads this one file and looks at the size of the listed files, instead of
//! parsing version files and checking thousands of assets.

use crate::java::Need;
use crate::meta::model::{Arg, Arguments};
use crate::platform::{Arch, Platform};
use pumice_base::instance::Loader;
use pumice_base::prelude::*;

/// Raise when the meaning of a field changes; older files are then rebuilt.
pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlanFile {
    /// Forward-slash path below the shared `meta` folder.
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetMode {
    /// The game reads the index and the object folder.
    Objects,
    /// 1.6 and 1.7.2: files by name in `assets/virtual/<index>`.
    Virtual,
    /// Up to 1.5.2: files by name in `resources` inside the game folder.
    Resources,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub schema: u32,
    /// Platform the files were chosen for.
    pub platform: String,
    pub arch: Arch,
    pub mc_version: String,
    pub loader: Option<Loader>,
    /// Id of the merged version, passed to the game as its version.
    pub version_id: String,
    pub version_type: String,
    /// When this Minecraft version came out. Decides which old options exist.
    pub released_ms: i64,
    pub java_major: u32,
    pub main_class: String,
    pub args: Arguments,
    /// The version file had no JVM arguments, so the launcher supplies the classic ones.
    pub old_format: bool,
    /// In order. The game's own jar is last.
    pub classpath: Vec<PlanFile>,
    /// Files that are not on the class path but without which the game does not start.
    pub required: Vec<PlanFile>,
    /// Below `meta`.
    pub natives: String,
    pub asset_index: String,
    pub asset_mode: AssetMode,
    /// `(JVM argument, file below meta)`
    pub logging: Option<(String, String)>,
    pub installed_at: i64,
}

pub fn file(ctx: &Ctx, instance: &str) -> PathBuf {
    ctx.paths.instance(instance).join("install.json")
}

impl Plan {
    pub fn need(&self) -> Need {
        Need { major: self.java_major, arch: self.arch }
    }

    pub fn is_for(&self, inst: &Instance) -> bool {
        self.schema == SCHEMA
            && self.platform == Platform::current().id()
            && self.mc_version == inst.mc_version
            && self.loader == inst.loader
    }

    /// The fast check before a launch: a few dozen file sizes, no hashing.
    pub fn missing(&self, meta: &Path) -> Option<String> {
        self.classpath
            .iter()
            .chain(&self.required)
            .find(|f| !std::fs::metadata(meta.join(&f.path)).is_ok_and(|m| m.is_file() && m.len() == f.size))
            .map(|f| f.path.clone())
            .or_else(|| (!meta.join(&self.natives).is_dir()).then(|| self.natives.clone()))
            .or_else(|| {
                let index = format!("assets/indexes/{}.json", self.asset_index);
                (!meta.join(&index).is_file()).then_some(index)
            })
            .or_else(|| self.logging.as_ref().filter(|(_, f)| !meta.join(f).is_file()).map(|(_, f)| f.clone()))
    }

    /// The window library of everything before 1.13.
    pub fn uses_lwjgl2(&self) -> bool {
        self.classpath.iter().any(|f| f.path.contains("org/lwjgl/lwjgl/lwjgl/2."))
    }

    pub fn client_jar(&self) -> Option<&PlanFile> {
        self.classpath.last()
    }

    /// Subfolders that the arguments expect below the natives folder (26.2 and newer).
    pub fn native_subfolders(&self) -> Vec<String> {
        const KEY: &str = "${natives_directory}/";
        let mut out = vec![];
        for a in &self.args.jvm {
            let values = match a {
                Arg::Plain(s) => std::slice::from_ref(s),
                Arg::Ruled { value, .. } => value.as_slice(),
            };
            out.extend(values.iter().filter_map(|v| v.split_once(KEY)).map(|(_, sub)| sub.to_string()));
        }
        out
    }
}

/// The plan of an instance, when there is one that still matches it.
pub async fn load(ctx: &Ctx, instance: &str) -> Result<Option<Plan>> {
    let inst = ctx.instances.get(instance)?;
    let path = file(ctx, instance);
    fsx::blocking(move || {
        // A plan written by another version of Pumice may not parse. It is rebuilt like a missing one.
        let plan = fsx::read_json_opt::<Plan>(&path).unwrap_or_else(|e| {
            tracing::info!("ignoring an old install record: {e}");
            None
        });
        Ok(plan.filter(|p| p.is_for(&inst)))
    })
    .await
}
