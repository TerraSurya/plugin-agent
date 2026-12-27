use clap::{Args, Subcommand};
use pa_adapters::builder::{self, Result, audit};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

#[derive(Debug, Subcommand)]
pub enum AuthorCommand {
    /// Create a canonical source or use --standalone for a project in the current directory.
    Init(Box<Create>),
    /// Add a new package profile without replacing existing targets.
    AddTarget {
        plugin: String,
        #[arg(long)]
        target: String,
        #[arg(long)]
        capability: Vec<String>,
        #[arg(long)]
        variant: Option<String>,
    },
    /// Validate components, upstream references, paths and target profiles.
    ValidateContract {
        #[arg(required_unless_present = "all", conflicts_with = "all")]
        plugin: Option<String>,
        #[arg(long)]
        all: bool,
    },
    /// Build one generated profile.
    Build {
        plugin: String,
        #[arg(long)]
        target: String,
        #[command(flatten)]
        publish: Publish,
    },
    /// Build all canonical profiles, excluding native-only plugins.
    BuildAll(Publish),
    /// Check a staged package. Use --native only in a trusted checkout.
    Check {
        plugin: String,
        #[arg(long)]
        target: String,
        #[arg(long)]
        native: bool,
        /// Require a declared license, minimum risk tiers and exact skill inventory.
        #[arg(long)]
        strict: bool,
        #[arg(long, default_value_t = 60)]
        timeout: u64,
    },
    /// Audit validators and native suites in a trusted checkout.
    AuditBuilders {
        #[arg(long, default_value = "all")]
        platform: String,
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        list: bool,
        #[arg(long)]
        no_tests: bool,
        #[arg(long, default_value_t = 60)]
        timeout: u64,
    },
    /// Inspect the embedded registry or validate a platform JSON file.
    Spec {
        #[command(subcommand)]
        action: Spec,
    },
    /// List installed source profiles.
    Catalog {
        /// Run strict checks and native validators in a trusted checkout.
        #[arg(long)]
        verify: bool,
        /// Use native validators from this trusted checkout instead of the catalog.
        #[arg(long, requires = "verify")]
        builders_root: Option<PathBuf>,
    },
    /// Invoke the registered native scaffolder in a trusted checkout.
    ScaffoldNative {
        plugin: String,
        #[arg(long)]
        target: String,
        #[arg(long)]
        template: String,
        #[arg(long)]
        app_name: Option<String>,
        #[arg(long)]
        display_name: Option<String>,
        #[arg(long)]
        output_dir: Option<PathBuf>,
    },
    /// Serve authoring tools over MCP stdio. Native scripts require --trusted-native.
    McpAuthor {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long)]
        trusted_native: bool,
    },
}
#[derive(Debug, Args)]
pub struct Publish {
    #[arg(long, default_value = "dist/plugins")]
    output_root: PathBuf,
    #[arg(long)]
    replace: bool,
}
#[derive(Debug, Subcommand)]
pub enum Spec {
    List,
    Validate { file: Option<PathBuf> },
}
#[derive(Debug, Args, serde::Deserialize)]
pub struct Create {
    plugin: String,
    #[arg(long = "target", required = true)]
    targets: Vec<String>,
    #[arg(long)]
    output_dir: Option<PathBuf>,
    /// Create ./<plugin> instead of ./plugins/<plugin>.
    #[arg(long, conflicts_with = "output_dir")]
    #[serde(default)]
    standalone: bool,
    #[arg(long)]
    app_name: Option<String>,
    #[arg(long)]
    display_name: Option<String>,
    #[arg(long)]
    license: Option<String>,
    /// Default starter language for CLI, hook and MCP (sh, python, typescript, rust, go, java).
    #[arg(long)]
    lang: Option<String>,
    #[arg(long)]
    cli_lang: Option<String>,
    #[arg(long)]
    hook_lang: Option<String>,
    #[arg(long)]
    mcp_lang: Option<String>,
    #[arg(long)]
    risk_tier: Option<u8>,
    #[arg(long)]
    upstream_provider: Option<String>,
    #[arg(long)]
    upstream_url: Option<String>,
    #[arg(long)]
    upstream_ref: Option<String>,
    #[arg(long)]
    upstream_mode: Option<String>,
    #[arg(long)]
    upstream_runner: Option<String>,
    /// Repeat for multiple named upstreams. Each value is a JSON object.
    #[arg(long="upstream",value_parser=parse_upstream)]
    #[serde(default)]
    upstreams: Vec<Value>,
}
fn parse_upstream(s: &str) -> std::result::Result<Value, String> {
    serde_json::from_str(s).map_err(|e| e.to_string())
}
impl Create {
    pub(super) fn execute(self, root: &Path) -> Result<Value> {
        if self.standalone && self.output_dir.is_some() {
            return Err("choose either standalone or output_dir".into());
        }
        let mut upstream = json!({});
        for (key, value) in [
            ("provider", self.upstream_provider),
            ("url", self.upstream_url),
            ("ref", self.upstream_ref),
            ("mode", self.upstream_mode),
            ("runner", self.upstream_runner),
        ] {
            if let Some(v) = value {
                upstream[key] = json!(v);
            }
        }
        let upstream = if upstream == json!({}) {
            None
        } else {
            if upstream.get("provider").is_none() || upstream.get("url").is_none() {
                return Err("provide both --upstream-provider and --upstream-url".into());
            }
            let default = if matches!(upstream["provider"].as_str(), Some("go" | "java")) {
                2
            } else {
                0
            };
            upstream["riskTier"] = json!(self.risk_tier.unwrap_or(default));
            Some(upstream)
        };
        let risk = if upstream.is_none() {
            self.risk_tier
        } else {
            None
        };
        builder::init(
            root,
            builder::Init {
                name: self.plugin,
                targets: self.targets,
                app: self.app_name,
                display: self.display_name,
                output: self
                    .output_dir
                    .or_else(|| self.standalone.then(|| PathBuf::from("."))),
                license: self.license,
                lang: self.lang,
                component_languages: [self.cli_lang, self.hook_lang, self.mcp_lang],
                risk,
                upstream,
                upstreams: self.upstreams,
            },
        )
    }
}
pub(super) fn publish(
    root: &Path,
    plugin: &str,
    target: &str,
    output: &Path,
    replace: bool,
) -> Result<Value> {
    let path = builder::build(root, plugin, target, output, replace)?;
    let mut data = json!({"ok":true,"plugin":plugin,"target":target,"path":path});
    if target == "codex-local" {
        let parent = path
            .parent()
            .ok_or("built package path has no parent directory")?;
        data["marketplace"] = json!(parent.join(".agents/plugins/marketplace.json"));
    }
    Ok(data)
}
pub fn run(command: AuthorCommand, json_mode: bool) -> Result<ExitCode> {
    let root = &std::env::current_dir()?;
    let data = match command {
        AuthorCommand::Init(create) => create.execute(root)?,
        AuthorCommand::AddTarget {
            plugin,
            target,
            capability,
            variant,
        } => builder::add_target(root, &plugin, &target, &capability, variant.as_deref())?,
        AuthorCommand::ValidateContract { plugin, .. } => {
            builder::validate_contract(root, plugin.as_deref())?
        }
        AuthorCommand::Build {
            plugin,
            target,
            publish: opts,
        } => publish(root, &plugin, &target, &opts.output_root, opts.replace)?,
        AuthorCommand::BuildAll(opts) => builder::build_all(root, &opts.output_root, opts.replace)?,
        AuthorCommand::Check {
            plugin,
            target,
            native,
            strict,
            timeout,
        } => builder::check_with_policy(
            root,
            &plugin,
            &target,
            native,
            strict,
            Duration::from_secs(timeout),
        )?,
        AuthorCommand::AuditBuilders {
            platform,
            strict,
            list,
            no_tests,
            timeout,
        } => {
            if list {
                audit::list(root)?
            } else {
                audit::audit(
                    root,
                    &platform,
                    strict,
                    !no_tests,
                    Duration::from_secs(timeout),
                )?
            }
        }
        AuthorCommand::Spec { action: Spec::List } => json!(*builder::SPECS),
        AuthorCommand::Spec {
            action: Spec::Validate { file },
        } => builder::validate_spec(file.as_deref())?,
        AuthorCommand::Catalog {
            verify,
            builders_root,
        } => {
            if verify {
                builder::verify_catalog(root, builders_root.as_deref().unwrap_or(root))?
            } else {
                let mut catalog = builder::catalog(root)?;
                catalog["ok"] = json!(true);
                catalog
            }
        }
        AuthorCommand::ScaffoldNative {
            plugin,
            target,
            template,
            app_name,
            display_name,
            output_dir,
        } => {
            let display = builder::title(&plugin, app_name.as_deref(), display_name.as_deref())?;
            audit::scaffold(
                root,
                &target,
                &plugin,
                &template,
                &display,
                output_dir.as_deref(),
            )?
        }
        AuthorCommand::McpAuthor {
            workspace,
            trusted_native,
        } => {
            super::author_mcp::serve(&workspace.canonicalize()?, trusted_native)?;
            return Ok(ExitCode::SUCCESS);
        }
    };
    if json_mode {
        println!("{data}");
    } else {
        println!("{}", serde_json::to_string_pretty(&data)?);
    }
    Ok(if data["ok"] == false {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_rejects_standalone_with_output_dir_and_partial_upstream() {
        let dir = tempfile::tempdir().unwrap();
        let both = Create {
            plugin: "demo".into(),
            targets: vec!["cursor".into()],
            output_dir: Some(PathBuf::from("out")),
            standalone: true,
            app_name: None,
            display_name: None,
            license: None,
            lang: None,
            cli_lang: None,
            hook_lang: None,
            mcp_lang: None,
            risk_tier: None,
            upstream_provider: None,
            upstream_url: None,
            upstream_ref: None,
            upstream_mode: None,
            upstream_runner: None,
            upstreams: vec![],
        };
        assert!(both.execute(dir.path()).is_err());

        let partial_up = Create {
            plugin: "demo".into(),
            targets: vec!["cursor".into()],
            output_dir: None,
            standalone: false,
            app_name: None,
            display_name: None,
            license: None,
            lang: None,
            cli_lang: None,
            hook_lang: None,
            mcp_lang: None,
            risk_tier: None,
            upstream_provider: Some("npm".into()),
            upstream_url: None,
            upstream_ref: None,
            upstream_mode: None,
            upstream_runner: None,
            upstreams: vec![],
        };
        assert!(partial_up.execute(dir.path()).is_err());
    }
}
