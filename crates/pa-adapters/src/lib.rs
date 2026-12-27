//! Platform target adapters (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`, `Cursor`)
//! and upstream component source providers (`LocalPlugins`, `GitSource`, `EccUpstream`).

pub mod builder;
pub mod doctor;
pub mod ecc;
pub mod git;
pub mod indexer;
pub mod inspector;
mod languages;
pub mod local;
pub mod manifest;
pub mod platform;
pub mod plugins;
pub mod scanner;
pub mod sniffer;
pub mod source;
pub mod tracks;

pub use ecc::{DEFAULT_ECC_REPO_URL, EccUpstreamSource};
pub use git::{
    ComponentGroup, GitSource, UpstreamIndex, index_upstream_tree, infer_component_group_label,
    resolve_head_sha, validate_source_id, xdg_sources_cache_dir,
};
pub use inspector::{
    DoctorReport, EnvVarCheck, RunnerCheck, UpstreamInspection, UpstreamUpdateStatus,
    inspect_upstream_spec, run_plugin_doctor, run_plugin_doctor_with,
};
pub use local::LocalPluginsSource;
pub use manifest::{
    ComponentUpstreamRef, ParsedComponentSpec, ParsedPluginMeta, PluginComponentDecl,
    PluginSourceManifest, PluginUpstreamDecl, parse_component_kind, parse_platforms,
    parse_risk_tier,
};
pub use platform::{
    ALL_PLATFORM_SPECS, AntigravityAdapter, ClaudeCodeAdapter, CodexAdapter, CursorAdapter,
    GatewaySavingsPreview, MCP_GATEWAY_FIXED_OVERHEAD_TOKENS, MCP_GATEWAY_SERVER_ID,
    McpEntryTemplate, OpenCodeAdapter, PACKAGE_SPECS_JSON, PlatformAdapter, PlatformSpec,
    SupportLevel, adapter_for, build_mcp_gateway_config_patch, collect_component_config_patch,
    collect_component_emitted_files, combine_hook_patches, estimate_gateway_savings,
    expected_mcp_config_key_path, extract_mcp_gateway_roots, platform_spec,
    sanitize_component_slug,
};
pub use scanner::scan_project_inventory;
pub use sniffer::{PluginFormat, SniffedPlugin, sniff_plugin_dir};
pub use source::{
    AdapterError, AdapterResult, DiscoveredComponent, PluginUpstreamMeta, SourceProvider,
};
