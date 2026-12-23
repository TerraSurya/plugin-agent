use std::path::{Path, PathBuf};

use pa_core::PlatformTarget;

/// Contract implemented by each supported AI platform target.
pub trait PlatformAdapter: Send + Sync {
    fn target(&self) -> PlatformTarget;

    /// Relative directory inside a project's primary folder where project-level
    /// skills are injected (e.g. `.agents/skills` or `.claude/skills`).
    fn project_skills_rel_dir(&self) -> &'static str;

    /// Computes the injection path for a single skill inside `primary_folder`.
    fn skill_target_path(&self, primary_folder: &Path, skill_id: &str) -> PathBuf {
        primary_folder
            .join(self.project_skills_rel_dir())
            .join(skill_id)
            .join("SKILL.md")
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct AntigravityAdapter;

impl PlatformAdapter for AntigravityAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::Antigravity
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".agents/skills"
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ClaudeCodeAdapter;

impl PlatformAdapter for ClaudeCodeAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::ClaudeCode
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".claude/skills"
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CodexAdapter;

impl PlatformAdapter for CodexAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::Codex
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".agents/skills"
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct OpenCodeAdapter;

impl PlatformAdapter for OpenCodeAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::OpenCode
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".opencode/skills"
    }
}

/// Returns the built-in adapter for a given [`PlatformTarget`].
pub fn adapter_for(target: PlatformTarget) -> Box<dyn PlatformAdapter> {
    match target {
        PlatformTarget::Antigravity => Box::new(AntigravityAdapter),
        PlatformTarget::ClaudeCode => Box::new(ClaudeCodeAdapter),
        PlatformTarget::Codex => Box::new(CodexAdapter),
        PlatformTarget::OpenCode => Box::new(OpenCodeAdapter),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_platform_skill_paths() {
        let root = Path::new("/workspace/demo");
        assert_eq!(
            adapter_for(PlatformTarget::Antigravity).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.agents/skills/rust-patterns/SKILL.md")
        );
        assert_eq!(
            adapter_for(PlatformTarget::ClaudeCode).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.claude/skills/rust-patterns/SKILL.md")
        );
        assert_eq!(
            adapter_for(PlatformTarget::OpenCode).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.opencode/skills/rust-patterns/SKILL.md")
        );
    }
}
