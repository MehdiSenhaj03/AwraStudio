//! Profile zero uses the existing Codex login. Other accounts sign in through
//! Codex in separate homes. Only labels and opaque identifiers go in settings.
use crate::studio::Studio;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use studio_ai::ProviderKind;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub choice: (String, String),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profiles {
    pub items: Vec<Profile>,
    pub active: u64,
}

impl Default for Profiles {
    fn default() -> Self {
        Self {
            items: vec![Profile {
                id: 0,
                name: "Principal".into(),
                choice: Default::default(),
            }],
            active: 0,
        }
    }
}
impl Profiles {
    pub fn index(&self) -> usize {
        self.items
            .iter()
            .position(|p| p.id == self.active)
            .unwrap_or(0)
    }
    pub fn names(&self) -> Vec<&str> {
        self.items.iter().map(|p| p.name.as_str()).collect()
    }
    pub fn home(&self) -> Option<PathBuf> {
        (self.active != 0).then(|| {
            crate::settings::config_dir()
                .join("codex-profiles")
                .join(format!("{:016x}", self.active))
        })
    }
    pub fn add(&mut self) {
        let mut n = self.items.len() + 1;
        while self.items.iter().any(|p| p.name == format!("Profil {n}")) {
            n += 1;
        }
        self.active = studio_core::model::new_id();
        self.items.push(Profile {
            id: self.active,
            name: format!("Profil {n}"),
            choice: Default::default(),
        });
    }
    pub fn rename(&mut self, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty()
            || self
                .items
                .iter()
                .any(|p| p.id != self.active && p.name.to_lowercase() == name.to_lowercase())
        {
            return false;
        }
        let idx = self.index();
        self.items[idx].name = name.to_owned();
        true
    }
}

impl Studio {
    // The conversation belongs to the project. The running worker already
    // owns its provider configuration, so switching only affects future turns.
    pub fn select_profile(&mut self, kind: ProviderKind, profiles: Profiles) {
        self.settings.ai.kind = kind;
        self.settings.chatgpt = profiles;
        self.profile_revision += 1;
        self.ui_revision += 1;
    }
}
