use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use pa_core::ProviderKind;

use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, SourceProvider};

pub use crate::indexer::{
    ComponentGroup, UpstreamIndex, index_upstream_tree, infer_component_group_label,
};

/// Resolves the cross-platform cache root for upstream source checkouts:
/// - `$XDG_CACHE_HOME/plugin-agent/sources` when set.
/// - On Windows: `%LOCALAPPDATA%/plugin-agent/sources` or `%USERPROFILE%/.cache/plugin-agent/sources`.
/// - On Unix: `$HOME/.cache/plugin-agent/sources`.
pub fn xdg_sources_cache_dir() -> AdapterResult<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.trim().is_empty()
    {
        return Ok(PathBuf::from(xdg).join("plugin-agent").join("sources"));
    }
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA")
            && !local.trim().is_empty()
        {
            return Ok(PathBuf::from(local).join("plugin-agent").join("sources"));
        }
        if let Ok(profile) = std::env::var("USERPROFILE")
            && !profile.trim().is_empty()
        {
            return Ok(PathBuf::from(profile)
                .join(".cache")
                .join("plugin-agent")
                .join("sources"));
        }
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Ok(PathBuf::from(home)
            .join(".cache")
            .join("plugin-agent")
            .join("sources"));
    }
    Err(AdapterError::Unavailable {
        id: "xdg-cache".into(),
        reason: "no cache directory environment variable is set".into(),
    })
}

/// Validates that a source identifier is safe for use as a single cache directory name.
pub fn validate_source_id(id: &str) -> AdapterResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if valid {
        Ok(())
    } else {
        Err(AdapterError::InvalidSourceId(id.to_string()))
    }
}

/// Read-only upstream Git source provider backed by the system `git` CLI (zero Node/npm).
#[derive(Debug, Clone)]
pub struct GitSource {
    id: String,
    repo_url: String,
    git_ref: String,
    cache_root: PathBuf,
}

fn validate_git_repo_url(url: &str) -> AdapterResult<()> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || url.starts_with('-')
        || trimmed.to_ascii_lowercase().starts_with("ext::")
        || url.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n')
    {
        return Err(AdapterError::Unavailable {
            id: url.to_string(),
            reason: "invalid git repository URL or path".to_string(),
        });
    }
    Ok(())
}

fn validate_git_ref(git_ref: &str) -> AdapterResult<()> {
    if git_ref.is_empty()
        || git_ref.starts_with('-')
        || git_ref
            .bytes()
            .any(|b| b == 0 || b == b'\r' || b == b'\n' || b.is_ascii_whitespace())
    {
        return Err(AdapterError::Unavailable {
            id: git_ref.to_string(),
            reason: "invalid git ref".to_string(),
        });
    }
    Ok(())
}

pub(crate) fn is_commit_sha(git_ref: &str) -> bool {
    (7..=40).contains(&git_ref.len()) && git_ref.bytes().all(|b| b.is_ascii_hexdigit())
}

impl GitSource {
    pub fn new(
        id: impl Into<String>,
        repo_url: impl Into<String>,
        git_ref: impl Into<String>,
        cache_root: impl Into<PathBuf>,
    ) -> AdapterResult<Self> {
        let id = id.into();
        let repo_url = repo_url.into();
        let git_ref = git_ref.into();
        validate_source_id(&id)?;
        validate_git_repo_url(&repo_url)?;
        validate_git_ref(&git_ref)?;
        Ok(Self {
            id,
            repo_url,
            git_ref,
            cache_root: cache_root.into(),
        })
    }

    pub fn from_xdg(
        id: impl Into<String>,
        repo_url: impl Into<String>,
        git_ref: impl Into<String>,
    ) -> AdapterResult<Self> {
        let cache_root = xdg_sources_cache_dir()?;
        Self::new(id, repo_url, git_ref, cache_root)
    }

    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    pub fn git_ref(&self) -> &str {
        &self.git_ref
    }

    pub fn checkout_dir(&self) -> PathBuf {
        self.cache_root.join(&self.id).join("repo")
    }

    pub fn index_path(&self) -> PathBuf {
        self.cache_root.join(&self.id).join("index.json")
    }

    /// Performs a shallow clone on first fetch or shallow fetch + detached checkout on update,
    /// returning the exact resolved `HEAD` commit SHA. Handles partial-checkout recovery,
    /// origin URL changes, and commit-SHA clone fallback.
    pub fn fetch_shallow(&self) -> AdapterResult<String> {
        let checkout = self.checkout_dir();
        if let Ok(meta) = fs::symlink_metadata(&checkout) {
            if meta.file_type().is_symlink() {
                return Err(AdapterError::Unavailable {
                    id: self.id.clone(),
                    reason: format!("git cache `{}` must not be a symlink", checkout.display()),
                });
            }
            if !checkout.join(".git").exists() {
                // Recover from a previously interrupted/partial checkout.
                let _ = fs::remove_dir_all(&checkout);
            }
        }

        if checkout.join(".git").exists() {
            let current_url = run_git_os(
                &[
                    OsStr::new("-C"),
                    checkout.as_os_str(),
                    OsStr::new("remote"),
                    OsStr::new("get-url"),
                    OsStr::new("origin"),
                ],
                "git remote get-url origin",
            )
            .ok()
            .map(|s| s.trim().to_string());
            if current_url.as_deref() != Some(self.repo_url.as_str()) {
                run_git_os(
                    &[
                        OsStr::new("-C"),
                        checkout.as_os_str(),
                        OsStr::new("remote"),
                        OsStr::new("set-url"),
                        OsStr::new("origin"),
                        OsStr::new("--"),
                        OsStr::new(&self.repo_url),
                    ],
                    "git remote set-url origin",
                )?;
            }
            run_git_os(
                &[
                    OsStr::new("-C"),
                    checkout.as_os_str(),
                    OsStr::new("fetch"),
                    OsStr::new("--depth"),
                    OsStr::new("1"),
                    OsStr::new("--"),
                    OsStr::new("origin"),
                    OsStr::new(&self.git_ref),
                ],
                "git fetch",
            )?;
            run_git_os(
                &[
                    OsStr::new("-C"),
                    checkout.as_os_str(),
                    OsStr::new("checkout"),
                    OsStr::new("--detach"),
                    OsStr::new("FETCH_HEAD"),
                ],
                "git checkout FETCH_HEAD",
            )?;
        } else {
            if let Some(parent) = checkout.parent() {
                fs::create_dir_all(parent).map_err(|source| AdapterError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            if is_commit_sha(&self.git_ref) {
                let clone_res = (|| -> AdapterResult<()> {
                    fs::create_dir_all(&checkout).map_err(|source| AdapterError::Io {
                        path: checkout.clone(),
                        source,
                    })?;
                    run_git_os(
                        &[OsStr::new("-C"), checkout.as_os_str(), OsStr::new("init")],
                        "git init",
                    )?;
                    run_git_os(
                        &[
                            OsStr::new("-C"),
                            checkout.as_os_str(),
                            OsStr::new("remote"),
                            OsStr::new("add"),
                            OsStr::new("origin"),
                            OsStr::new("--"),
                            OsStr::new(&self.repo_url),
                        ],
                        "git remote add origin",
                    )?;
                    run_git_os(
                        &[
                            OsStr::new("-C"),
                            checkout.as_os_str(),
                            OsStr::new("fetch"),
                            OsStr::new("--depth"),
                            OsStr::new("1"),
                            OsStr::new("--"),
                            OsStr::new("origin"),
                            OsStr::new(&self.git_ref),
                        ],
                        "git fetch sha",
                    )?;
                    run_git_os(
                        &[
                            OsStr::new("-C"),
                            checkout.as_os_str(),
                            OsStr::new("checkout"),
                            OsStr::new("--detach"),
                            OsStr::new("FETCH_HEAD"),
                        ],
                        "git checkout FETCH_HEAD",
                    )?;
                    Ok(())
                })();
                if let Err(err) = clone_res {
                    let _ = fs::remove_dir_all(&checkout);
                    return Err(err);
                }
            } else {
                run_git_os(
                    &[
                        OsStr::new("clone"),
                        OsStr::new("--depth"),
                        OsStr::new("1"),
                        OsStr::new("--branch"),
                        OsStr::new(&self.git_ref),
                        OsStr::new("--single-branch"),
                        OsStr::new("--"),
                        OsStr::new(&self.repo_url),
                        checkout.as_os_str(),
                    ],
                    "git clone --depth 1",
                )?;
            }
        }

        resolve_head_sha(&checkout)
    }

    /// Indexes the cached checkout (skills, rules, agents, commands, hooks) with exact SHA
    /// and saves `index.json` alongside the cache entry.
    pub fn build_and_save_index(&self) -> AdapterResult<UpstreamIndex> {
        let checkout = self.checkout_dir();
        if !checkout.exists() {
            return Err(AdapterError::Unavailable {
                id: self.id.clone(),
                reason: format!("git cache `{}` not fetched yet", checkout.display()),
            });
        }
        let commit_sha = resolve_head_sha(&checkout).ok();
        let index = index_upstream_tree(
            &self.id,
            &self.repo_url,
            &self.git_ref,
            commit_sha,
            &checkout,
        )?;
        index.save_json(&self.index_path())?;
        Ok(index)
    }
}

impl SourceProvider for GitSource {
    fn source_id(&self) -> &str {
        &self.id
    }

    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Git
    }

    fn discover(&self) -> AdapterResult<Vec<DiscoveredComponent>> {
        let index = self.build_and_save_index()?;
        Ok(index.components)
    }
}

/// Resolves the current `HEAD` commit SHA of a Git checkout.
pub fn resolve_head_sha(repo_dir: &Path) -> AdapterResult<String> {
    let out = run_git_os(
        &[
            OsStr::new("-C"),
            repo_dir.as_os_str(),
            OsStr::new("rev-parse"),
            OsStr::new("HEAD"),
        ],
        "git rev-parse HEAD",
    )?;
    Ok(out.trim().to_string())
}

fn run_git_os(args: &[&OsStr], label: &str) -> AdapterResult<String> {
    let mut cmd = Command::new("git");
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "http:https:ssh:git:file")
        .args(args);
    let output =
        crate::doctor::run_command_with_timeout(&mut cmd, std::time::Duration::from_secs(120))
            .map_err(|e| AdapterError::GitCommand {
                command: label.to_string(),
                stderr: e,
            })?;
    if !output.status.success() {
        return Err(AdapterError::GitCommand {
            command: label.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use pa_core::{ComponentKind, RiskTier};

    use super::*;
    use crate::indexer::contains_token_reference;

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(path, content).expect("write");
    }

    fn run_git(args: &[&str], label: &str) -> AdapterResult<String> {
        let os_args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        run_git_os(&os_args, label)
    }

    #[test]
    fn rejects_unsafe_source_ids() {
        assert!(validate_source_id("ecc").is_ok());
        assert!(validate_source_id("team_skills-2").is_ok());
        assert!(validate_source_id("../escape").is_err());
        assert!(validate_source_id("UPPER").is_err());
        assert!(validate_source_id("").is_err());
    }

    #[test]
    fn indexes_skills_rules_agents_commands_hooks_and_references() {
        let root = unique_temp_dir("pa_index_test");
        write_file(
            &root.join("skills/base-rules/SKILL.md"),
            "---\nname: base-rules\ndescription: Core coding rules\n---\nAlways handle errors.\n",
        );
        write_file(
            &root.join("skills/rust-patterns/SKILL.md"),
            "---\nname: rust-patterns\ndescription: Rust idioms\n---\nCombine with `base-rules` before editing.\n",
        );
        write_file(
            &root.join("skills/rust-patterns/scripts/check.sh"),
            "#!/bin/sh\necho ok\n",
        );
        write_file(&root.join("rules/security.md"), "Never commit secrets.\n");
        write_file(
            &root.join("rules/rust/security.md"),
            "Avoid unwrap in libs.\n",
        );
        write_file(
            &root.join("agents/reviewer.md"),
            "Focus on correctness first.\n",
        );
        write_file(&root.join("commands/audit.md"), "Run audit checks.\n");
        write_file(&root.join("hooks/pre-commit.sh"), "#!/bin/sh\nexit 0\n");
        write_file(&root.join("hooks/README.md"), "Hook documentation.\n");

        let index = index_upstream_tree(
            "ecc",
            "https://example.invalid/ecc",
            "main",
            Some("deadbeef".into()),
            &root,
        )
        .expect("index");

        let by_id: BTreeMap<_, _> = index
            .components
            .iter()
            .map(|c| (c.id.as_str(), c))
            .collect();
        assert_eq!(by_id["base-rules"].risk_tier, RiskTier::Tier0Declarative);
        assert_eq!(by_id["rust-patterns"].risk_tier, RiskTier::Tier1Executable);
        assert_eq!(by_id["rust-patterns"].references, vec!["base-rules"]);
        assert_eq!(by_id["rule:security"].kind, ComponentKind::Rule);
        assert_eq!(by_id["rule:rust-security"].kind, ComponentKind::Rule);
        assert_eq!(by_id["agent:reviewer"].kind, ComponentKind::Agent);
        assert_eq!(by_id["command:audit"].risk_tier, RiskTier::Tier1Executable);
        assert_eq!(
            by_id["hook:pre-commit"].risk_tier,
            RiskTier::Tier1Executable
        );
        assert!(!by_id.contains_key("hook:README"));

        let graph = index.to_skill_graph();
        let closure = graph
            .resolve_closure(&["rust-patterns".into()])
            .expect("closure");
        assert_eq!(closure, vec!["base-rules", "rust-patterns"]);

        let idx_file = root.join("index.json");
        index.save_json(&idx_file).expect("save");
        let loaded = UpstreamIndex::load_json(&idx_file).expect("load");
        assert_eq!(loaded, index);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn git_source_shallow_clones_recovers_partial_updates_origin_and_pins_sha() {
        let work = unique_temp_dir("pa_git_source_test");
        let origin = work.join("origin");
        let origin2 = work.join("origin2");
        let cache = work.join("cache");
        fs::create_dir_all(&origin).expect("origin dir");

        write_file(
            &origin.join("skills/demo-skill/SKILL.md"),
            "---\nname: demo-skill\ndescription: Demo upstream skill\n---\nHello v1.\n",
        );

        run_git(
            &["-C", &origin.to_string_lossy(), "init", "-b", "main"],
            "init",
        )
        .unwrap();
        run_git(
            &[
                "-C",
                &origin.to_string_lossy(),
                "config",
                "user.email",
                "t@e.invalid",
            ],
            "email",
        )
        .unwrap();
        run_git(
            &[
                "-C",
                &origin.to_string_lossy(),
                "config",
                "user.name",
                "Test",
            ],
            "name",
        )
        .unwrap();
        run_git(&["-C", &origin.to_string_lossy(), "add", "."], "add").unwrap();
        run_git(
            &["-C", &origin.to_string_lossy(), "commit", "-m", "v1"],
            "commit",
        )
        .unwrap();
        let sha_v1 = resolve_head_sha(&origin).unwrap();

        // Simulate partial checkout without .git — must recover cleanly.
        let source =
            GitSource::new("demo", origin.to_string_lossy(), "main", &cache).expect("git source");
        fs::create_dir_all(source.checkout_dir()).unwrap();
        fs::write(source.checkout_dir().join("stale"), "partial").unwrap();

        let fetched_sha = source.fetch_shallow().expect("shallow clone");
        assert_eq!(fetched_sha, sha_v1);
        assert!(!source.checkout_dir().join("stale").exists());

        // Advance origin and ensure shallow fetch updates pinned SHA & content hash.
        let index_v1 = source.build_and_save_index().unwrap();
        write_file(
            &origin.join("skills/demo-skill/SKILL.md"),
            "---\nname: demo-skill\ndescription: Demo upstream skill\n---\nHello v2 updated.\n",
        );
        run_git(&["-C", &origin.to_string_lossy(), "add", "."], "add v2").unwrap();
        run_git(
            &["-C", &origin.to_string_lossy(), "commit", "-m", "v2"],
            "commit v2",
        )
        .unwrap();
        let sha_v2 = resolve_head_sha(&origin).unwrap();
        let fetched_v2 = source.fetch_shallow().unwrap();
        assert_eq!(fetched_v2, sha_v2);
        let index_v2 = source.build_and_save_index().unwrap();
        assert_ne!(
            index_v1.components[0].content_hash,
            index_v2.components[0].content_hash
        );

        // Origin URL refresh when pointing existing cache entry at a new repo URL.
        fs::create_dir_all(&origin2).unwrap();
        write_file(
            &origin2.join("skills/other/SKILL.md"),
            "---\nname: other\ndescription: Other repo\n---\nOther.\n",
        );
        run_git(
            &["-C", &origin2.to_string_lossy(), "init", "-b", "main"],
            "init2",
        )
        .unwrap();
        run_git(
            &[
                "-C",
                &origin2.to_string_lossy(),
                "config",
                "user.email",
                "t@e.invalid",
            ],
            "email2",
        )
        .unwrap();
        run_git(
            &[
                "-C",
                &origin2.to_string_lossy(),
                "config",
                "user.name",
                "Test",
            ],
            "name2",
        )
        .unwrap();
        run_git(&["-C", &origin2.to_string_lossy(), "add", "."], "add2").unwrap();
        run_git(
            &["-C", &origin2.to_string_lossy(), "commit", "-m", "o2"],
            "commit2",
        )
        .unwrap();
        let sha_o2 = resolve_head_sha(&origin2).unwrap();
        let switched =
            GitSource::new("demo", origin2.to_string_lossy(), "main", &cache).expect("switched");
        assert_eq!(switched.fetch_shallow().unwrap(), sha_o2);

        // Clone by exact commit SHA fallback.
        let by_sha =
            GitSource::new("demo-sha", origin.to_string_lossy(), &sha_v1, &cache).expect("sha src");
        assert_eq!(by_sha.fetch_shallow().unwrap(), sha_v1);

        let _ = fs::remove_dir_all(&work);
    }

    #[cfg(unix)]
    #[test]
    fn index_upstream_tree_skips_symlinks() {
        let work = unique_temp_dir("pa_git_symlink_escape");
        let root = work.join("source");
        let outside = work.join("outside");
        write_file(
            &outside.join("skills/escaped/SKILL.md"),
            "---\nname: escaped\ndescription: Secret outside\n---\nSecret\n",
        );
        write_file(&outside.join("rule-secret.md"), "# Secret Rule\n");
        write_file(
            &root.join("skills/legit/SKILL.md"),
            "---\nname: legit\ndescription: Safe skill\n---\nSafe body\n",
        );
        fs::create_dir_all(root.join("rules")).expect("mkdir rules");
        fs::create_dir_all(root.join("skills/linked-file")).expect("mkdir linked-file");
        std::os::unix::fs::symlink(
            outside.join("skills/escaped"),
            root.join("skills/linked-dir"),
        )
        .expect("symlink dir");
        std::os::unix::fs::symlink(
            outside.join("skills/escaped/SKILL.md"),
            root.join("skills/linked-file/SKILL.md"),
        )
        .expect("symlink SKILL.md");
        std::os::unix::fs::symlink(outside.join("rule-secret.md"), root.join("rules/secret.md"))
            .expect("symlink rule");

        let index =
            index_upstream_tree("demo", "local", "main", None, &root).expect("index upstream");
        let ids: Vec<&str> = index.components.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["legit"]);

        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn groups_marketplace_subplugins_and_folder_categories() {
        let root = unique_temp_dir("pa_git_grouping");
        write_file(
            &root.join(".claude-plugin/marketplace.json"),
            r#"{
  "name": "mega-pack",
  "plugins": [
    {"name": "pack-rust", "source": "./plugins/rust"},
    {"name": "pack-web", "source": {"source": "local", "path": "./plugins/web"}}
  ]
}"#,
        );
        write_file(
            &root.join("plugins/rust/skills/cargo-check/SKILL.md"),
            "---\nname: cargo-check\ndescription: Rust check\n---\nBody\n",
        );
        write_file(
            &root.join("plugins/rust/skills/clippy-fix/SKILL.md"),
            "---\nname: clippy-fix\ndescription: Clippy fix\n---\nBody\n",
        );
        write_file(
            &root.join("plugins/web/skills/css-grid/SKILL.md"),
            "---\nname: css-grid\ndescription: CSS grid\n---\nBody\n",
        );
        write_file(
            &root.join("skills/security/audit-a/SKILL.md"),
            "---\nname: audit-a\ndescription: Sec A\n---\nBody\n",
        );
        write_file(
            &root.join("skills/security/audit-b/SKILL.md"),
            "---\nname: audit-b\ndescription: Sec B\n---\nBody\n",
        );

        let idx = index_upstream_tree("mega", "local", "main", None, &root).expect("index");
        assert_eq!(idx.catalog_plugins, vec!["pack-rust", "pack-web"]);
        let groups = idx.component_groups();
        let group_labels: Vec<&str> = groups.iter().map(|g| g.label.as_str()).collect();
        assert!(group_labels.contains(&"pack-rust"));
        assert!(group_labels.contains(&"pack-web"));
        assert!(group_labels.contains(&"skills/security"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn git_source_rejects_option_injection_and_handles_utf8_refs() {
        let tmp = unique_temp_dir("git_sec");
        assert!(GitSource::new("bad", "--upload-pack=sh -c id", "main", &tmp).is_err());
        assert!(GitSource::new("bad", "ext::sh -c id", "main", &tmp).is_err());
        assert!(GitSource::new("bad", "EXT::sh -c id", "main", &tmp).is_err());
        assert!(
            GitSource::new("bad", "https://example.invalid/repo.git", "--option", &tmp).is_err()
        );
        assert!(
            GitSource::new("bad", "https://example.invalid/repo.git", "bad ref", &tmp).is_err()
        );

        assert!(contains_token_reference("xélan élan", "élan"));
        assert!(!contains_token_reference("x日本語", "日本語"));
        assert!(contains_token_reference("x日本語 日本語", "日本語"));
        assert!(!contains_token_reference("xélan", "élan"));
        let _ = fs::remove_dir_all(&tmp);
    }
}
