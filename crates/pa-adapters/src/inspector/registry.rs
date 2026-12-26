//! Version discovery only. Registry coordinates do not imply an executable or a license.
use super::*;
use std::process::Command;

pub(super) fn fetch(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args([
            "--disable",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            "10",
            "--max-filesize",
            "1048576",
            "--",
            url,
        ])
        .output()
        .map_err(|_| "curl is required for unpinned coordinates")?;
    if !output.status.success() || output.stdout.len() > 1_048_576 {
        return Err("registry lookup failed".into());
    }
    String::from_utf8(output.stdout).map_err(|_| "invalid registry encoding".into())
}

fn segment(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !s.contains("..")
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-+".contains(&c))
}

pub(super) fn inspect(
    provider: ProviderKind,
    input: &str,
    runner: Option<String>,
    get: impl FnOnce(&str) -> Result<String, String>,
) -> AdapterResult<UpstreamInspection> {
    let error = |reason: &str| AdapterError::Unavailable {
        id: input.into(),
        reason: reason.into(),
    };
    let go = provider == ProviderKind::Go;
    let (target, pin, url, default) = if go {
        let mut parts = input.split('@');
        let module = parts.next().unwrap_or_default();
        let pin = parts.next();
        if parts.next().is_some()
            || !module.split('/').all(segment)
            || !module
                .split('/')
                .next()
                .is_some_and(|host| host.contains('.'))
        {
            return Err(error("expected Go module path or module@vX.Y.Z"));
        }
        let mut path = String::new();
        for c in module.chars() {
            if c.is_ascii_uppercase() {
                path.push('!');
            }
            path.push(c.to_ascii_lowercase());
        }
        (
            module,
            pin,
            format!("https://proxy.golang.org/{path}/@latest"),
            "go",
        )
    } else {
        let (group, rest) = input
            .split_once(':')
            .ok_or_else(|| error("expected group:artifact[:version]"))?;
        let (artifact, pin) = rest
            .split_once(':')
            .map_or((rest, None), |(a, p)| (a, Some(p)));
        if !group.split('.').all(segment) || !segment(artifact) {
            return Err(error("invalid Maven coordinate"));
        }
        let path = group.replace('.', "/");
        (
            &input[..group.len() + 1 + artifact.len()],
            pin,
            format!("https://repo.maven.apache.org/maven2/{path}/{artifact}/maven-metadata.xml"),
            "java",
        )
    };
    let version = if let Some(pin) = pin {
        pin.to_owned()
    } else {
        let body = get(&url).map_err(|msg| error(&msg))?;
        if go {
            serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v["Version"].as_str().map(str::to_owned))
        } else {
            let doc =
                roxmltree::Document::parse(&body).map_err(|_| error("invalid Maven metadata"))?;
            let versions = doc
                .root_element()
                .children()
                .find(|n| n.has_tag_name("versioning"))
                .ok_or_else(|| error("missing Maven versioning"))?;
            ["release", "latest"].into_iter().find_map(|tag| {
                versions
                    .children()
                    .find(|n| n.has_tag_name(tag))?
                    .text()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
        }
        .ok_or_else(|| error("missing registry version"))?
    };
    if !segment(&version)
        || (go
            && !regex::Regex::new(r"^v[0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9_.+-]+)?$")
                .expect("valid Go version pattern")
                .is_match(&version))
    {
        return Err(error("invalid version"));
    }
    Ok(UpstreamInspection {
        provider,
        target: target.into(),
        runner: Some(runner.unwrap_or_else(|| default.into())),
        risk_tier: RiskTier::Tier2Runtime,
        version: Some(version),
        license: None,
        recommended_invocation: None,
        recommended_mcp: None,
        prerequisites: vec![format!("{default} on PATH")],
        detected_format: None,
        catalog_plugins: vec![],
        warnings: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProviderKind::{Go, Java};

    #[test]
    fn registry_versions() {
        let go = inspect(Go, "github.com/Acme/Test", None, |url| {
            assert_eq!(
                url,
                "https://proxy.golang.org/github.com/!acme/!test/@latest"
            );
            Ok(r#"{"Version":"v1.2.3"}"#.into())
        })
        .unwrap();
        assert_eq!(go.version.as_deref(), Some("v1.2.3"));
        for (release, expected) in [("<release> 2.0 </release>", "2.0"), ("", "3-rc")] {
            let java = inspect(Java, "org.example:demo", None, |url| {
                assert_eq!(
                    url,
                    "https://repo.maven.apache.org/maven2/org/example/demo/maven-metadata.xml"
                );
                Ok(format!(
                    "<metadata><versioning><latest>3-rc</latest>{release}</versioning></metadata>"
                ))
            })
            .unwrap();
            assert_eq!(java.version.as_deref(), Some(expected));
        }
    }

    #[test]
    fn pinned_or_invalid_never_fetch() {
        for (provider, target, pin) in [
            (Go, "example.com/pkg", "@v1.0.0"),
            (Java, "org.example:demo", ":1.0"),
        ] {
            let report = inspect_upstream_spec(provider, &format!("{target}{pin}"), None).unwrap();
            assert_eq!(report.target, target);
            assert_eq!(report.version.as_deref(), Some(&pin[1..]));
            assert!(inspect(provider, target, None, |_| Ok("{}".into())).is_err());
        }
        for (provider, input) in [
            (Go, "example.com/../x"),
            (Go, "example.org/test@vbogus"),
            (Go, "example.org/a?ref=x"),
            (Java, "a..b:jar"),
            (Java, "g:a:1:2"),
        ] {
            assert!(inspect(provider, input, None, |_| panic!("unexpected network")).is_err());
        }
    }
}
