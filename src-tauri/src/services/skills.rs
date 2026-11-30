//! Agent skills served from the bundled resources.

use std::{path::PathBuf, sync::Arc};

use log::warn;
use rmcp::{
    handler::server::skill_catalog::SkillCatalog,
    model::{ResourceContents, Skill},
    schemars,
};
use serde::Serialize;

/// Skill catalog inside the bundled resources.
pub const SKILLS_RESOURCE_PATH: &str = "resources/skills";

/// One entry returned by the `list_skills` tool.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct SkillSummary {
    pub uri: String,
    pub name: String,
    pub description: String,
}

/// Result of the `load_skill` tool.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct LoadedSkill {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub contents: String,
}

/// Skill catalog loaded from the bundled resources.
#[derive(Clone, Default)]
pub struct SkillStore {
    catalog: Option<Arc<SkillCatalog>>,
}

impl SkillStore {
    /// Loads every skill below `root`; failures only disable skills.
    pub fn from_dir(root: impl Into<PathBuf>) -> Self {
        match SkillCatalog::from_dir(root) {
            Ok(catalog) => Self {
                catalog: Some(Arc::new(catalog)),
            },
            Err(error) => {
                warn!("Skills unavailable: {error}");
                Self::default()
            }
        }
    }

    /// The loaded catalog, or `None` when skills could not be loaded.
    pub fn catalog(&self) -> Option<&SkillCatalog> {
        self.catalog.as_deref()
    }

    /// Lists skills with the metadata needed to choose one.
    pub fn list(&self) -> Result<Vec<SkillSummary>, String> {
        let catalog = self.catalog().ok_or_else(skills_unavailable)?;

        Ok(catalog
            .skills()
            .into_iter()
            .map(|skill| SkillSummary {
                uri: skill.uri,
                name: skill.frontmatter.name,
                description: skill.frontmatter.description,
            })
            .collect())
    }

    /// Loads a skill's `SKILL.md` by name or URI.
    pub fn load(&self, query: &str) -> Result<LoadedSkill, String> {
        let skill = self.find(query)?;
        let contents = self
            .catalog()
            .ok_or_else(skills_unavailable)?
            .read_resource(&skill.uri)
            .and_then(|result| {
                result
                    .contents
                    .into_iter()
                    .find_map(|contents| match contents {
                        ResourceContents::TextResourceContents { text, .. } => Some(text),
                        _ => None,
                    })
            })
            .ok_or_else(|| format!("skill {} has no readable instructions", skill.uri))?;

        Ok(LoadedSkill {
            uri: skill.uri,
            name: skill.frontmatter.name,
            description: skill.frontmatter.description,
            contents,
        })
    }

    /// Finds a skill by name or `SKILL.md` URI.
    fn find(&self, query: &str) -> Result<Skill, String> {
        self.catalog()
            .ok_or_else(skills_unavailable)?
            .skills()
            .into_iter()
            .find(|skill| skill.uri == query || skill.frontmatter.name == query)
            .ok_or_else(|| format!("unknown skill {query}"))
    }
}

fn skills_unavailable() -> String {
    "skills are unavailable".to_owned()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn lists_and_loads_the_bundled_skill() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(SKILLS_RESOURCE_PATH);
        let store = SkillStore::from_dir(root);
        let skills = store.list().expect("list skills");

        assert!(
            skills
                .iter()
                .any(|skill| skill.name == "building-micro-apps")
        );
        assert!(skills.iter().any(|skill| skill.name == "app-databases"));

        let skill = store.load("building-micro-apps").expect("load skill");
        assert!(skill.contents.contains("# Building a micro app"));

        let database = store.load("app-databases").expect("load database skill");
        assert!(database.contents.contains("# App databases"));
    }
}
