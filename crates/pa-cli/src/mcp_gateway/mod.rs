mod stdio;
mod tools;

#[cfg(test)]
mod tests;

pub use stdio::run_stdio;
#[cfg(test)]
pub(crate) use stdio::run_stdio_loop;
pub(crate) use stdio::serve;

use std::collections::BTreeMap;
use std::path::PathBuf;

use pa_core::SkillCandidate;

use crate::skill_loader::load_indexed_skills;

pub(super) const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
pub(super) const DEFAULT_SEARCH_BUDGET_TOKENS: usize = 2000;
pub(super) const MAX_FRAME_BYTES: usize = 1_048_576; // 1 MiB per JSON-RPC frame
pub(super) const MAX_RESOURCE_BYTES: u64 = 1_048_576; // 1 MiB per Tier-3 resource

pub(super) const ERR_PARSE: i64 = -32700;
pub(super) const ERR_INVALID_REQUEST: i64 = -32600;
pub(super) const ERR_METHOD_NOT_FOUND: i64 = -32601;
pub(super) const ERR_INVALID_PARAMS: i64 = -32602;
pub(super) const ERR_INTERNAL: i64 = -32603;

/// Indexed metadata for a single skill served by the read-only MCP gateway.
#[derive(Debug, Clone)]
pub struct GatewaySkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub depends_on: Vec<String>,
    pub tokens: usize,
    pub skill_dir: PathBuf,
    pub skill_md_path: PathBuf,
}

/// In-memory skill index backing `pa mcp-gateway`.
#[derive(Debug, Clone)]
pub struct GatewayState {
    skills: BTreeMap<String, GatewaySkill>,
    candidates: Vec<SkillCandidate>,
}

impl GatewayState {
    /// Builds a deterministic, read-only skill index from one or more root directories.
    ///
    /// First root wins on duplicate skill IDs; symlinked `SKILL.md` files, paths escaping
    /// their root, oversized files (>1 MiB), invalid UTF-8, and unparseable frontmatter are
    /// skipped so indexed skills stay aligned with `load_skill`. Diagnostics go to `stderr` only.
    pub fn from_roots(roots: &[PathBuf]) -> Result<Self, String> {
        if roots.is_empty() {
            return Err("at least one --root directory is required".to_string());
        }

        let mut skills: BTreeMap<String, GatewaySkill> = BTreeMap::new();

        for root in roots {
            let loaded = load_indexed_skills(root, "mcp-gateway", true)?;
            for skill in loaded {
                if skill.native_only {
                    continue;
                }
                if skills.contains_key(&skill.id) {
                    eprintln!(
                        "mcp-gateway: skipping duplicate skill `{}` from {}",
                        skill.id,
                        root.display()
                    );
                    continue;
                }
                skills.insert(
                    skill.id.clone(),
                    GatewaySkill {
                        id: skill.id,
                        name: skill.name,
                        description: skill.description,
                        depends_on: skill.depends_on,
                        tokens: skill.tokens,
                        skill_dir: skill.skill_dir,
                        skill_md_path: skill.skill_md_path,
                    },
                );
            }
        }

        let candidates = skills
            .values()
            .map(|s| SkillCandidate {
                id: s.id.clone(),
                name: s.name.clone(),
                description: s.description.clone(),
                depends_on: s.depends_on.clone(),
                tokens: s.tokens,
            })
            .collect();

        Ok(Self { skills, candidates })
    }
}
