//! What a pack put into an instance (`instances/<id>/pack.json`), the base of the next merge.

use crate::merge::{BaseFile, Rules};
use crate::stage::ManualFile;
use pumice_base::instance::Loader;
use pumice_base::prelude::*;
use pumice_content::install::Pick;
use std::collections::BTreeMap;

/// Your own changes to a pack. They are applied again after every update of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct PackOverrides {
    /// Versions to use instead of the pack's.
    pub replaced: Vec<Pick>,
    /// Mods that stay switched off: a path, `mod:<id>`, or `<provider>:<project>`.
    pub disabled: Vec<String>,
    /// Added after the arguments the pack brings.
    pub extra_jvm_args: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PackState {
    pub version: u32,
    pub mc_version: String,
    pub loader: Option<Loader>,
    /// Every file of the installed version, as the pack has it.
    pub files: BTreeMap<String, BaseFile>,
    /// Optional files that were not wanted, by key.
    pub refused: Vec<String>,
    pub jvm_args: Vec<String>,
    pub overrides: PackOverrides,
}

impl PackState {
    fn path(ctx: &Ctx, id: &str) -> PathBuf {
        ctx.paths.instance(id).join("pack.json")
    }
    pub fn load(ctx: &Ctx, id: &str) -> Result<Self> {
        Ok(fsx::read_json_opt(&Self::path(ctx, id))?.unwrap_or_default())
    }
    pub fn save(&mut self, ctx: &Ctx, id: &str) -> Result<()> {
        self.version = 1;
        fsx::write_json(&Self::path(ctx, id), self)
    }
    pub fn forget(ctx: &Ctx, id: &str) -> Result<()> {
        fsx::remove_all(&Self::path(ctx, id))
    }

    pub fn rules(&self) -> Rules {
        Rules {
            replaced: self.overrides.replaced.iter().map(|p| crate::model::key(&p.provider, &p.project_id)).collect(),
            disabled: self.overrides.disabled.iter().cloned().collect(),
            ..Default::default()
        }
    }
}

const EXT: &str = "packs";

/// Files the player still has to fetch. Kept on the instance itself so that lists can show it.
pub fn needs_manual(i: &Instance) -> Vec<ManualFile> {
    i.ext.get(EXT).and_then(|v| serde_json::from_value(v["needsManual"].clone()).ok()).unwrap_or_default()
}

pub fn set_needs_manual(i: &mut Instance, list: &[ManualFile]) {
    if list.is_empty() {
        i.ext.shift_remove(EXT);
    } else {
        i.ext.insert(EXT.into(), json!({ "needsManual": list }));
    }
}
