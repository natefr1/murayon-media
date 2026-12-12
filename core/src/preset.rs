//! Presets: documented, versioned JSON (see docs/PRESETS.md).

use crate::spec::{Conv, ImgOpts};
use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    /// Schema version of this file format.
    pub v: u32,
    pub id: String,
    pub name: String,
    /// Group shown in the preset browser (Platforms, Editing, Devices, Audio, Images, ...).
    pub group: String,
    /// video | audio | image
    pub kind: String,
    pub note: String,
    /// Revision of the preset content, bumped when platform requirements change.
    pub rev: u32,
    pub conv: Option<Conv>,
    pub img: Option<ImgOpts>,
    #[serde(skip)]
    pub builtin: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Pack {
    pub v: u32,
    pub presets: Vec<Preset>,
}

#[derive(Debug, thiserror::Error)]
pub enum PresetErr {
    #[error("This preset file isn't valid: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("This preset file uses schema v{0}, newer than this app supports (v{SCHEMA})")]
    Newer(u32),
}

pub fn builtins() -> Vec<Preset> {
    let pack: Pack = serde_json::from_str(include_str!("../../presets/builtin.json")).expect("built-in presets parse");
    pack.presets.into_iter().map(|mut p| {
        p.builtin = true;
        p
    }).collect()
}

/// Parse a single preset or a pack.
pub fn parse(json: &str) -> Result<Vec<Preset>, PresetErr> {
    let val: serde_json::Value = serde_json::from_str(json)?;
    let v = val.get("v").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    if v > SCHEMA {
        return Err(PresetErr::Newer(v));
    }
    if val.get("presets").is_some() {
        Ok(serde_json::from_value::<Pack>(val)?.presets)
    } else {
        Ok(vec![serde_json::from_value::<Preset>(val)?])
    }
}

pub fn to_json(p: &[Preset]) -> String {
    let pack = Pack { v: SCHEMA, presets: p.iter().cloned().map(|mut p| {
        p.v = SCHEMA;
        p
    }).collect() };
    serde_json::to_string_pretty(&pack).unwrap_or_default()
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn builtins_load() {
        let b = builtins();
        assert!(b.len() >= 19);
        for p in &b {
            assert!(p.conv.is_some() || p.img.is_some(), "{}", p.id);
            if let Some(c) = &p.conv {
                assert!(crate::fmt::get(&c.fmt).is_some(), "{}", p.id);
            }
        }
        let j = to_json(&b[..2]);
        assert_eq!(parse(&j).unwrap().len(), 2);
        assert!(parse(r#"{"v":9,"presets":[]}"#).is_err());
    }
}
