use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use pa_core::{
    ComponentKind, ConfigFormat, ConfigKeyPatch, DesiredConfigPatch, InjectionMode, RiskTier,
    normalize_lexical,
};

use crate::source::{AdapterError, AdapterResult};

use super::config_patch::{
    build_opencode_local_mcp_value, build_standard_stdio_mcp_value, escape_json_pointer_segment,
    format_toml_key_segment, json_value_to_toml_value,
};
use super::targets::{McpEntryTemplate, platform_spec};
use super::{PlatformAdapter, to_posix_path};

/// Reserved MCP server identifier emitted for zero-file `InjectionStrategy::McpGateway`.
pub const MCP_GATEWAY_SERVER_ID: &str = "plugin-agent-gateway";

/// Estimated fixed MCP tool-schema overhead (tokens) for `pa mcp-gateway` (3 small read-only tools).
pub const MCP_GATEWAY_FIXED_OVERHEAD_TOKENS: usize = 240;

/// Copy-vs-Gateway token footprint comparison for a project's selected skills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GatewaySavingsPreview {
    pub copy_skill_tokens: usize,
    pub gateway_overhead_tokens: usize,
    pub saved_tokens: usize,
    pub savings_percent: u8,
    pub skill_count: usize,
}

/// Estimates token savings from serving `skill_count` skills over `pa mcp-gateway`
/// instead of eagerly copying `copy_skill_tokens` into platform directories.
pub fn estimate_gateway_savings(
    copy_skill_tokens: usize,
    skill_count: usize,
) -> GatewaySavingsPreview {
    if skill_count == 0 {
        return GatewaySavingsPreview::default();
    }
    let gateway_overhead_tokens = MCP_GATEWAY_FIXED_OVERHEAD_TOKENS;
    let saved_tokens = copy_skill_tokens.saturating_sub(gateway_overhead_tokens);
    let savings_percent =
        ((saved_tokens.saturating_mul(100)) / copy_skill_tokens.max(1)).min(100) as u8;
    GatewaySavingsPreview {
        copy_skill_tokens,
        gateway_overhead_tokens,
        saved_tokens,
        savings_percent,
        skill_count,
    }
}

fn validate_and_dedupe_gateway_roots(roots: &[PathBuf]) -> AdapterResult<Vec<String>> {
    let mut unique = BTreeSet::new();
    for root in roots {
        let raw = root.to_string_lossy();
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('-')
            || raw.bytes().any(|b| b == 0 || b.is_ascii_control())
        {
            return Err(AdapterError::Unavailable {
                id: MCP_GATEWAY_SERVER_ID.to_string(),
                reason: format!("invalid MCP gateway root `{trimmed}`"),
            });
        }
        let path = Path::new(trimmed);
        if !path.is_absolute() {
            return Err(AdapterError::Unavailable {
                id: MCP_GATEWAY_SERVER_ID.to_string(),
                reason: format!("MCP gateway root `{trimmed}` must be an absolute path"),
            });
        }
        let normalized = fs::canonicalize(path).unwrap_or_else(|_| normalize_lexical(path));
        unique.insert(normalized.to_string_lossy().into_owned());
    }
    if unique.is_empty() {
        return Err(AdapterError::Unavailable {
            id: MCP_GATEWAY_SERVER_ID.to_string(),
            reason: "at least one non-empty absolute root directory is required for MCP gateway"
                .to_string(),
        });
    }
    Ok(unique.into_iter().collect())
}

/// Builds a key-level JSON/TOML configuration patch pointing a platform's MCP config
/// at `pa mcp-gateway --root <r1> [--root <r2> ...]` for zero-file dynamic skill loading.
pub fn build_mcp_gateway_config_patch(
    adapter: &dyn PlatformAdapter,
    target_root: &Path,
    roots: &[PathBuf],
    mode: InjectionMode,
    pa_binary: Option<&str>,
) -> AdapterResult<DesiredConfigPatch> {
    if let Some(reason) = adapter.unsupported_reason(ComponentKind::McpServer) {
        return Err(AdapterError::Unavailable {
            id: MCP_GATEWAY_SERVER_ID.to_string(),
            reason: reason.to_string(),
        });
    }

    let Some((rel_path, format)) = adapter.config_target_for(target_root, ComponentKind::McpServer)
    else {
        return Err(AdapterError::Unavailable {
            id: MCP_GATEWAY_SERVER_ID.to_string(),
            reason: format!(
                "target `{}` does not support MCP config merging",
                adapter.target().as_str()
            ),
        });
    };

    let unique_roots = validate_and_dedupe_gateway_roots(roots)?;
    let command = pa_binary
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("pa");

    let mut args = vec!["mcp-gateway".to_string()];
    for root in &unique_roots {
        args.push("--root".to_string());
        args.push(root.clone());
    }

    let container_key = platform_spec(adapter.target()).mcp_json_container_key;
    let (key_path, serialized_value) = match format {
        ConfigFormat::Json => {
            let val = if platform_spec(adapter.target()).mcp_entry_template
                == McpEntryTemplate::OpenCodeV2
            {
                build_opencode_local_mcp_value(command, &args, None)
            } else {
                build_standard_stdio_mcp_value(command, &args, None)
            };
            let serialized =
                serde_json::to_string(&val).map_err(|err| AdapterError::Unavailable {
                    id: MCP_GATEWAY_SERVER_ID.to_string(),
                    reason: format!("failed serializing MCP gateway JSON: {err}"),
                })?;
            (
                format!(
                    "/{container_key}/{}",
                    escape_json_pointer_segment(MCP_GATEWAY_SERVER_ID)
                ),
                serialized,
            )
        }
        ConfigFormat::Toml => {
            let val = build_standard_stdio_mcp_value(command, &args, None);
            let serialized = json_value_to_toml_value(&val, MCP_GATEWAY_SERVER_ID)?;
            (
                format!(
                    "{container_key}.{}",
                    format_toml_key_segment(MCP_GATEWAY_SERVER_ID)
                ),
                serialized,
            )
        }
    };

    Ok(DesiredConfigPatch {
        component_id: MCP_GATEWAY_SERVER_ID.to_string(),
        source_id: "pa-gateway".to_string(),
        source_url: String::new(),
        commit_sha: String::new(),
        risk_tier: RiskTier::Tier2Runtime,
        mode,
        target_rel_path: to_posix_path(&rel_path),
        format,
        patches: vec![ConfigKeyPatch {
            key_path,
            serialized_value,
        }],
    })
}
