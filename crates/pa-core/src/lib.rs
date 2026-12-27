//! Pure-Rust, zero-UI core engine for Plugin Agent.
//!
//! Contains domain models, `SKILL.md` frontmatter parsing, deterministic token
//! budget estimation, skill dependency graph resolution, and conflict-aware
//! diff/sync planning.

pub mod error;
pub mod frontmatter;
pub mod fs_guard;
pub mod graph;
pub mod injector;
pub mod inventory;
pub mod markdown;
pub mod merge;
pub mod model;
pub mod reducer;
pub mod retrieval;
pub mod router;
pub mod skill;
pub mod sync;
pub mod tokens;

pub use error::{CoreError, CoreResult};
pub use fs_guard::{
    atomic_write_bytes, normalize_lexical, read_regular_bytes_bounded,
    read_regular_file_utf8_bounded, validate_relative_path, walk_files_no_symlinks,
};
pub use graph::{GraphPreview, SkillGraph};
pub use injector::{
    DesiredInjection, InjectionReport, LOCKFILE_REL_PATH, MANIFEST_REL_PATH, MemberFolderKind,
    MultiTargetInjectionReport, TargetSyncResult, apply_multi_target_injection,
    apply_multi_target_injection_with_patches, apply_project_injection,
    apply_project_injection_with_patches, build_project_manifest, classify_member_folders,
    decode_overlay_config_key, encode_overlay_config_key, inject_cursor_mdc_globs,
    inject_paths_frontmatter, load_lockfile, load_manifest, plan_project_injection,
    resolve_git_common_dir, save_lockfile, save_manifest, sync_git_info_exclude,
};
pub use inventory::{
    ComponentOwnership, CrossSourceSlugCollision, FolderRole, NativeCollisionKind,
    NativeCollisionWarning, NativeComponentEntry, ProjectInventory, SlugCollisionStrategy,
    classify_ownership, detect_cross_source_slug_collisions, detect_native_collisions,
    extract_frontmatter_paths, resolve_effective_slug,
};
pub use merge::{
    ConfigFileMergeResult, ConfigFormat, ConfigKeyPatch, DesiredConfigPatch, PlannedKeyMerge,
    canonical_json_hash, canonical_toml_hash, canonical_value_hash, infer_config_format,
    merge_config_file, parse_json_pointer, parse_toml_path,
};
pub use model::{
    ComponentKind, ComponentOrigin, ComponentSelection, InjectionMode, InjectionStrategy,
    LockEntry, OwnedKeyEntry, PlatformTarget, ProjectLockfile, ProjectManifest, ProjectWorkspace,
    ProviderKind, RiskTier, UpstreamSpec, truncate_prefix,
};
pub use reducer::{ReduceOptions, ReducedSkill, reduce_skill_markdown};
pub use retrieval::{
    RetrievalRequest, RetrievalResult, SkillCandidate, lexical_scores, personalized_pagerank,
    retrieve_within_budget,
};
pub use router::{HubEntry, RouterOptions, SplitSkill, compile_hub_router, split_oversized_skill};
pub use skill::{SkillDocument, parse_skill_markdown};
pub use sync::{PlannedFileChange, SyncActionKind, SyncPlan, plan_file_sync, sha256_hex};
pub use tokens::{
    BudgetSummary, BudgetWarning, SKILL_BODY_LINE_WARN_THRESHOLD, SkillTokenReport, TokenEstimate,
    detect_overlapping_scopes, estimate_skill_dir_tokens, estimate_skill_tokens,
    estimate_text_tokens, summarize_budget, summarize_budget_with_extras,
};
