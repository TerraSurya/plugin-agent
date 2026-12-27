use super::*;

pub(super) fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let d = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
    fs::create_dir_all(d.join(".git/info")).expect("mkdir .git/info");
    d
}

#[test]
fn injects_and_replaces_paths_frontmatter() {
    let md = "---\nname: web-skill\ndescription: Web rules\n---\n# Body\n";
    let out = inject_paths_frontmatter(md, &["apps/web/**".into()]);
    assert!(out.contains("paths:\n  - \"apps/web/**\""));
    assert!(out.contains("# Body"));

    let replaced = inject_paths_frontmatter(&out, &["packages/ui/**".into()]);
    assert!(replaced.contains("  - \"packages/ui/**\""));
    assert!(!replaced.contains("apps/web/**"));
}

#[test]
fn syncs_local_overlay_and_team_lockfile_idempotently() {
    let root = temp_dir("pa_inject_test");
    fs::write(root.join(".git/info/exclude"), "*.log\n").expect("seed exclude");

    let desired = vec![
        DesiredInjection {
            component_id: "team-skill".into(),
            source_id: "ecc".into(),
            source_url: "https://example.invalid/ecc".into(),
            commit_sha: Some("aaa111".into()),
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: ".agents/skills/team-skill/SKILL.md".into(),
            content: b"---\nname: team-skill\ndescription: Team\n---\nHello\n".to_vec(),
            scope_paths: vec![],
        },
        DesiredInjection {
            component_id: "local-skill".into(),
            source_id: "ecc".into(),
            source_url: "https://example.invalid/ecc".into(),
            commit_sha: Some("aaa111".into()),
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::LocalOverlay,
            target_rel_path: ".agents/skills/local-skill/SKILL.md".into(),
            content: b"---\nname: local-skill\ndescription: Local\n---\nBody\n".to_vec(),
            scope_paths: vec!["services/api/**".into()],
        },
    ];

    // Dry run writes nothing.
    let dry = apply_project_injection(
        &root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &desired,
        true,
    )
    .expect("dry run");
    assert_eq!(dry.written_files.len(), 2);
    assert!(!root.join(".agents/skills/team-skill/SKILL.md").exists());

    // Real run writes both, puts only TeamCommitted in lockfile, and updates .git/info/exclude.
    let r1 = apply_project_injection(
        &root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &desired,
        false,
    )
    .expect("apply 1");
    assert_eq!(r1.written_files.len(), 2);
    assert!(r1.updated_lockfile.entries.contains_key("team-skill"));
    assert!(!r1.updated_lockfile.entries.contains_key("local-skill"));

    let exclude = fs::read_to_string(root.join(".git/info/exclude")).expect("exclude");
    assert!(exclude.contains("*.log"));
    assert!(exclude.contains(".agents/skills/local-skill/SKILL.md"));
    assert!(!exclude.contains("team-skill"));

    let local_emitted =
        fs::read_to_string(root.join(".agents/skills/local-skill/SKILL.md")).expect("read");
    assert!(local_emitted.contains("services/api/**"));

    // Second run is a clean no-op (idempotent).
    let overlay_hashes = BTreeMap::from([(
        ".agents/skills/local-skill/SKILL.md".into(),
        sha256_hex(&desired[1].rendered_bytes()),
    )]);
    let r2 = apply_project_injection(
        &root,
        &r1.updated_lockfile,
        &overlay_hashes,
        &desired,
        false,
    )
    .expect("apply 2");
    assert_eq!(r2.plan.pending_mutation_count(), 0);
    assert!(r2.written_files.is_empty());

    // Local user edit triggers conflict protection without clobbering.
    fs::write(
        root.join(".agents/skills/team-skill/SKILL.md"),
        "user custom edit\n",
    )
    .expect("edit");
    let mut desired_v2 = desired.clone();
    desired_v2[0].content = b"---\nname: team-skill\ndescription: Team v2\n---\nUpdated\n".to_vec();
    let r3 = apply_project_injection(
        &root,
        &r1.updated_lockfile,
        &overlay_hashes,
        &desired_v2,
        false,
    )
    .expect("apply conflict");
    assert!(
        r3.skipped_conflicts
            .contains(&".agents/skills/team-skill/SKILL.md".to_string())
    );
    let kept = fs::read_to_string(root.join(".agents/skills/team-skill/SKILL.md")).expect("kept");
    assert_eq!(kept, "user custom edit\n");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn classifies_monorepo_subfolders_and_external_targets() {
    let base = temp_dir("pa_classify_test");
    let primary = base.join("mono");
    let web = primary.join("packages/web");
    let sibling = base.join("sibling-repo");
    fs::create_dir_all(&web).expect("mkdir web");
    fs::create_dir_all(sibling.join(".git")).expect("mkdir sibling .git");
    let worktree = base.join("wt-repo");
    fs::create_dir_all(&worktree).expect("mkdir wt");
    fs::write(worktree.join(".git"), "gitdir: ../mono/.git/worktrees/wt\n")
        .expect("write .git file");

    let members = vec![
        PathBuf::new(),
        primary.clone(),
        primary.join("."),
        web.clone(),
        primary.join("packages/./web"),
        sibling.clone(),
        worktree.clone(),
    ];

    let classified = classify_member_folders(&primary, &members);
    assert_eq!(classified.len(), 3);
    assert_eq!(
        classified[0],
        (
            web,
            MemberFolderKind::MonorepoSubfolder {
                rel_glob: "packages/web/**".into(),
            },
        )
    );
    assert_eq!(
        classified[1],
        (
            sibling.clone(),
            MemberFolderKind::ExternalTarget {
                root: sibling,
                is_git_repo: true,
            },
        )
    );
    assert_eq!(
        classified[2],
        (
            worktree.clone(),
            MemberFolderKind::ExternalTarget {
                root: worktree,
                is_git_repo: true,
            },
        )
    );

    // Non-existent paths fall back to lexical normalization.
    let virt_primary = Path::new("/virtual/workspace/mono");
    let virt_members = vec![
        PathBuf::from("/virtual/workspace/mono/packages/../packages/api"),
        PathBuf::from("/virtual/workspace/mono/."),
        PathBuf::from("/virtual/workspace/external-lib"),
        PathBuf::from("/virtual/workspace/mono2"),
    ];
    let virt_classified = classify_member_folders(virt_primary, &virt_members);
    assert_eq!(virt_classified.len(), 3);
    assert_eq!(
        virt_classified[0].1,
        MemberFolderKind::MonorepoSubfolder {
            rel_glob: "packages/api/**".into(),
        }
    );
    assert_eq!(
        virt_classified[1].1,
        MemberFolderKind::ExternalTarget {
            root: PathBuf::from("/virtual/workspace/external-lib"),
            is_git_repo: false,
        }
    );
    assert_eq!(
        virt_classified[2].1,
        MemberFolderKind::ExternalTarget {
            root: PathBuf::from("/virtual/workspace/mono2"),
            is_git_repo: false,
        }
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn applies_multi_target_injection_and_cleans_up_to_zero() {
    use crate::model::{ComponentKind, ProviderKind};

    let base = temp_dir("pa_multi_target_test");
    let primary = base.join("mono");
    let web = primary.join("packages/web");
    let sibling = base.join("sibling");
    fs::create_dir_all(primary.join(".git/info")).expect("mkdir primary .git/info");
    fs::create_dir_all(&web).expect("mkdir web");
    fs::create_dir_all(sibling.join(".git/info")).expect("mkdir sibling .git/info");
    fs::write(primary.join(".git/info/exclude"), "*.log\n").expect("seed primary exclude");
    fs::write(sibling.join(".git/info/exclude"), "*.tmp\n").expect("seed sibling exclude");

    let members = vec![web.clone(), sibling.clone()];
    let desired = vec![
        DesiredInjection {
            component_id: "team-skill".into(),
            source_id: "ecc".into(),
            source_url: "https://example.invalid/ecc".into(),
            commit_sha: Some("abc123".into()),
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: ".agents/skills/team-skill/SKILL.md".into(),
            content: b"---\nname: team-skill\ndescription: Team\n---\nTeam body\n".to_vec(),
            scope_paths: vec![],
        },
        DesiredInjection {
            component_id: "local-skill".into(),
            source_id: "ecc".into(),
            source_url: "https://example.invalid/ecc".into(),
            commit_sha: Some("abc123".into()),
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::LocalOverlay,
            target_rel_path: ".agents/skills/local-skill/SKILL.md".into(),
            content: b"---\nname: local-skill\ndescription: Local\n---\nLocal body\n".to_vec(),
            scope_paths: vec![],
        },
    ];

    let manifest_tmpl = build_project_manifest(
        Some(2000),
        vec![
            UpstreamSpec {
                id: "ecc".into(),
                provider: ProviderKind::Git,
                url: "https://example.invalid/ecc".into(),
                git_ref: Some("main".into()),
                runner: None,
                risk_tier: RiskTier::Tier0Declarative,
                license: Some("MIT".into()),
            },
            UpstreamSpec {
                id: "unused".into(),
                provider: ProviderKind::Git,
                url: "https://example.invalid/unused".into(),
                git_ref: None,
                runner: None,
                risk_tier: RiskTier::Tier0Declarative,
                license: None,
            },
        ],
        vec![
            ComponentSelection {
                id: "team-skill".into(),
                source_id: "ecc".into(),
                kind: ComponentKind::Skill,
                mode: InjectionMode::TeamCommitted,
                paths: vec![],
                origin: None,
            },
            ComponentSelection {
                id: "local-skill".into(),
                source_id: "unused".into(),
                kind: ComponentKind::Skill,
                mode: InjectionMode::LocalOverlay,
                paths: vec![],
                origin: None,
            },
        ],
    );

    let r1 = apply_multi_target_injection(
        &primary,
        &members,
        &[],
        &desired,
        &BTreeMap::new(),
        Some(&manifest_tmpl),
        false,
    )
    .expect("initial multi-target apply");
    assert_eq!(r1.targets.len(), 2);
    assert!(r1.targets[0].is_primary);
    assert_eq!(r1.targets[0].effective_scopes, vec!["packages/web/**"]);
    assert!(!r1.targets[1].is_primary);
    assert!(r1.targets[1].effective_scopes.is_empty());

    // Primary has injected paths: frontmatter; sibling has clean frontmatter.
    let primary_team =
        fs::read_to_string(primary.join(".agents/skills/team-skill/SKILL.md")).expect("p team");
    assert!(primary_team.contains("paths:\n  - \"packages/web/**\""));
    let sibling_team =
        fs::read_to_string(sibling.join(".agents/skills/team-skill/SKILL.md")).expect("s team");
    assert!(!sibling_team.contains("paths:"));

    // Both targets have manifest.toml, lock.json, and .git/info/exclude overlay block.
    let primary_manifest = load_manifest(&primary).expect("load primary manifest");
    assert_eq!(primary_manifest.components.len(), 1);
    assert_eq!(
        primary_manifest.components[0].paths,
        vec!["packages/web/**"]
    );
    assert_eq!(primary_manifest.upstreams.len(), 1);
    assert_eq!(primary_manifest.upstreams[0].id, "ecc");

    let sibling_manifest = load_manifest(&sibling).expect("load sibling manifest");
    assert_eq!(sibling_manifest.components.len(), 1);
    assert!(sibling_manifest.components[0].paths.is_empty());
    assert_eq!(sibling_manifest.upstreams.len(), 1);

    let primary_lock = load_lockfile(&primary).expect("load primary lock");
    assert!(primary_lock.entries.contains_key("team-skill"));
    assert!(!primary_lock.entries.contains_key("local-skill"));
    let sibling_lock = load_lockfile(&sibling).expect("load sibling lock");
    assert!(sibling_lock.entries.contains_key("team-skill"));
    assert!(!sibling_lock.entries.contains_key("local-skill"));

    let primary_exclude =
        fs::read_to_string(primary.join(".git/info/exclude")).expect("primary exclude");
    assert!(primary_exclude.contains("*.log"));
    assert!(primary_exclude.contains(".agents/skills/local-skill/SKILL.md"));
    let sibling_exclude =
        fs::read_to_string(sibling.join(".git/info/exclude")).expect("sibling exclude");
    assert!(sibling_exclude.contains("*.tmp"));
    assert!(sibling_exclude.contains(".agents/skills/local-skill/SKILL.md"));

    // Collect overlay hashes per target to simulate local state on re-sync to zero.
    let mut overlay_by_target = BTreeMap::new();
    for t in &r1.targets {
        let mut local_with_scope = desired[1].clone();
        local_with_scope.scope_paths = t.effective_scopes.clone();
        let hashes = BTreeMap::from([(
            local_with_scope.target_rel_path.clone(),
            sha256_hex(&local_with_scope.rendered_bytes()),
        )]);
        overlay_by_target.insert(t.target_root.to_string_lossy().into_owned(), hashes);
    }

    let empty_manifest = build_project_manifest(Some(2000), vec![], vec![]);
    let r2 = apply_multi_target_injection(
        &primary,
        &members,
        &[],
        &[],
        &overlay_by_target,
        Some(&empty_manifest),
        false,
    )
    .expect("cleanup multi-target apply");
    assert_eq!(r2.targets.len(), 2);

    for target in [&primary, &sibling] {
        assert!(!target.join(".agents/skills/team-skill/SKILL.md").exists());
        assert!(!target.join(".agents/skills/local-skill/SKILL.md").exists());

        let lock = load_lockfile(target).expect("lock after cleanup");
        assert!(lock.entries.is_empty());

        let manifest = load_manifest(target).expect("manifest after cleanup");
        assert!(manifest.components.is_empty());
        assert!(manifest.upstreams.is_empty());

        let exclude =
            fs::read_to_string(target.join(".git/info/exclude")).expect("exclude after cleanup");
        assert!(!exclude.contains(EXCLUDE_BEGIN));
        assert!(!exclude.contains("local-skill"));
    }
    assert!(
        fs::read_to_string(primary.join(".git/info/exclude"))
            .expect("p exc")
            .contains("*.log")
    );
    assert!(
        fs::read_to_string(sibling.join(".git/info/exclude"))
            .expect("s exc")
            .contains("*.tmp")
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn team_conflict_preserves_lockfile_and_omits_untracked_preexisting_file() {
    let root = temp_dir("pa_team_conflict_lock");
    let rel = ".agents/skills/team-skill/SKILL.md";
    let full = root.join(rel);
    fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
    fs::write(&full, "pre-existing user file\n").expect("seed");

    let desired = vec![DesiredInjection {
        component_id: "team-skill".into(),
        source_id: "ecc".into(),
        source_url: "https://example.invalid/ecc".into(),
        commit_sha: Some("bbb222".into()),
        risk_tier: RiskTier::Tier0Declarative,
        mode: InjectionMode::TeamCommitted,
        target_rel_path: rel.into(),
        content: b"---\nname: team-skill\ndescription: New\n---\nBody\n".to_vec(),
        scope_paths: vec![],
    }];

    // Untracked pre-existing file conflicts and must NOT be recorded in lockfile.
    let r_untracked = apply_project_injection(
        &root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &desired,
        false,
    )
    .expect("apply untracked conflict");
    assert_eq!(r_untracked.skipped_conflicts, vec![rel.to_string()]);
    assert!(r_untracked.updated_lockfile.entries.is_empty());
    assert_eq!(
        fs::read_to_string(&full).expect("read"),
        "pre-existing user file\n"
    );

    // Tracked file edited locally preserves its previous hash on update conflict and removal-to-zero.
    let v1_bytes = b"---\nname: team-skill\ndescription: v1\n---\nV1\n";
    let v1_hash = sha256_hex(v1_bytes);
    let prev_lock = ProjectLockfile {
        schema_version: 1,
        entries: BTreeMap::from([(
            "team-skill".into(),
            LockEntry {
                component_id: "team-skill".into(),
                source_id: "ecc".into(),
                source_url: "https://example.invalid/ecc".into(),
                commit_sha: Some("aaa111".into()),
                content_hash: v1_hash.clone(),
                risk_tier: RiskTier::Tier0Declarative,
                emitted_files: BTreeMap::from([(rel.into(), v1_hash.clone())]),
                owned_config_keys: BTreeMap::new(),
                origin: None,
            },
        )]),
    };
    let r_update = apply_project_injection(&root, &prev_lock, &BTreeMap::new(), &desired, false)
        .expect("apply update conflict");
    assert_eq!(r_update.skipped_conflicts, vec![rel.to_string()]);
    assert_eq!(
        r_update.updated_lockfile.entries["team-skill"].emitted_files[rel],
        v1_hash
    );
    assert_eq!(
        r_update.updated_lockfile.entries["team-skill"]
            .commit_sha
            .as_deref(),
        Some("aaa111")
    );

    let r_remove = apply_project_injection(&root, &prev_lock, &BTreeMap::new(), &[], false)
        .expect("apply remove conflict");
    assert_eq!(r_remove.skipped_conflicts, vec![rel.to_string()]);
    assert_eq!(
        r_remove.updated_lockfile.entries["team-skill"].emitted_files[rel],
        v1_hash
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn updates_and_cleans_info_exclude_for_linked_git_worktree() {
    let base = temp_dir("pa_worktree_exclude");
    let main_git = base.join("main-repo/.git");
    let wt_gitdir = main_git.join("worktrees/wt");
    let wt_root = base.join("wt");
    fs::create_dir_all(main_git.join("info")).expect("mkdir common info");
    fs::create_dir_all(&wt_gitdir).expect("mkdir wt gitdir");
    fs::create_dir_all(&wt_root).expect("mkdir wt root");
    fs::write(main_git.join("info/exclude"), "*.log\n").expect("seed exclude");
    fs::write(wt_gitdir.join("commondir"), "../..\n").expect("write commondir");
    fs::write(
        wt_root.join(".git"),
        "gitdir: ../main-repo/.git/worktrees/wt\n",
    )
    .expect("write .git file");

    let desired = vec![DesiredInjection {
        component_id: "local-skill".into(),
        source_id: "ecc".into(),
        source_url: "https://example.invalid/ecc".into(),
        commit_sha: Some("aaa111".into()),
        risk_tier: RiskTier::Tier0Declarative,
        mode: InjectionMode::LocalOverlay,
        target_rel_path: ".agents/skills/local-skill/SKILL.md".into(),
        content: b"---\nname: local-skill\ndescription: Local\n---\nBody\n".to_vec(),
        scope_paths: vec![],
    }];

    let _ = apply_project_injection(
        &wt_root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &desired,
        false,
    )
    .expect("apply wt overlay");

    let exclude_after =
        fs::read_to_string(main_git.join("info/exclude")).expect("read common exclude");
    assert!(exclude_after.contains("*.log"));
    assert!(exclude_after.contains(EXCLUDE_BEGIN));
    assert!(exclude_after.contains(".agents/skills/local-skill/SKILL.md"));

    let overlay_hashes = BTreeMap::from([(
        ".agents/skills/local-skill/SKILL.md".into(),
        sha256_hex(&desired[0].rendered_bytes()),
    )]);
    let _ = apply_project_injection(
        &wt_root,
        &ProjectLockfile::default(),
        &overlay_hashes,
        &[],
        false,
    )
    .expect("cleanup wt overlay");

    let exclude_cleaned =
        fs::read_to_string(main_git.join("info/exclude")).expect("read cleaned exclude");
    assert!(exclude_cleaned.contains("*.log"));
    assert!(!exclude_cleaned.contains(EXCLUDE_BEGIN));
    assert!(!exclude_cleaned.contains("local-skill"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn overlay_config_key_encoding_handles_hash_paths_legacy_and_toml_roundtrip() {
    // File path containing `#` must NOT be parsed as a config key overlay entry.
    assert_eq!(
        decode_overlay_config_key(".agents/skills/c#/SKILL.md"),
        None
    );

    let encoded = encode_overlay_config_key(".mcp.json", "/mcpServers/srv");
    assert_eq!(
        decode_overlay_config_key(&encoded),
        Some((".mcp.json", "/mcpServers/srv"))
    );

    // Legacy `#` entries still decode for `.json#/ptr` and `.toml#dotted.key`.
    assert_eq!(
        decode_overlay_config_key(".mcp.json#/mcpServers/srv"),
        Some((".mcp.json", "/mcpServers/srv"))
    );
    assert_eq!(
        decode_overlay_config_key(".codex/config.toml#mcp_servers.srv"),
        Some((".codex/config.toml", "mcp_servers.srv"))
    );

    // Verify TOML round-trip (matches `cockpit.toml` persistence format).
    let mut map = BTreeMap::new();
    map.insert(encoded.clone(), "deadbeef".to_string());
    map.insert(
        ".agents/skills/c#/SKILL.md".to_string(),
        "cafebabe".to_string(),
    );
    let serialized = toml::to_string_pretty(&map).expect("toml serialize");
    let parsed: BTreeMap<String, String> = toml::from_str(&serialized).expect("toml deserialize");
    assert_eq!(parsed, map);
}

#[test]
fn rejects_traversal_duplicate_targets_and_unclosed_exclude_marker() {
    let root = temp_dir("pa_injector_guards");

    let bad_traversal = vec![DesiredInjection {
        component_id: "esc".into(),
        source_id: "src".into(),
        source_url: String::new(),
        commit_sha: None,
        risk_tier: RiskTier::Tier0Declarative,
        mode: InjectionMode::TeamCommitted,
        target_rel_path: "../escape.md".into(),
        content: b"bad".to_vec(),
        scope_paths: vec![],
    }];
    assert!(
        apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &bad_traversal,
            true,
        )
        .is_err()
    );
    assert!(
        apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &bad_traversal,
            false,
        )
        .is_err()
    );

    let dup_targets = vec![
        DesiredInjection {
            component_id: "a".into(),
            source_id: "src".into(),
            source_url: String::new(),
            commit_sha: None,
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: ".agents/skills/dup/SKILL.md".into(),
            content: b"one".to_vec(),
            scope_paths: vec![],
        },
        DesiredInjection {
            component_id: "b".into(),
            source_id: "src".into(),
            source_url: String::new(),
            commit_sha: None,
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: ".agents/skills/dup/SKILL.md".into(),
            content: b"two".to_vec(),
            scope_paths: vec![],
        },
    ];
    assert!(
        apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &dup_targets,
            false,
        )
        .is_err()
    );

    // Unclosed BEGIN marker must error instead of truncating user entries.
    let exclude = root.join(".git/info/exclude");
    let corrupted = format!("*.log\n{EXCLUDE_BEGIN}\n.agents/skills/old/SKILL.md\nkeep-me\n");
    fs::write(&exclude, &corrupted).expect("write corrupted exclude");
    assert!(sync_git_info_exclude(&root, &[]).is_err());
    assert_eq!(fs::read_to_string(&exclude).unwrap(), corrupted);

    // Rollback restores/removes written files when exclude sync fails.
    let ok_desired = vec![DesiredInjection {
        component_id: "ok".into(),
        source_id: "src".into(),
        source_url: String::new(),
        commit_sha: None,
        risk_tier: RiskTier::Tier0Declarative,
        mode: InjectionMode::LocalOverlay,
        target_rel_path: ".agents/skills/ok/SKILL.md".into(),
        content: b"hello".to_vec(),
        scope_paths: vec![],
    }];
    assert!(
        apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &ok_desired,
            false,
        )
        .is_err()
    );
    assert!(!root.join(".agents/skills/ok/SKILL.md").exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn does_not_claim_untracked_file_matching_desired_bytes() {
    let root = temp_dir("pa_untracked_same_bytes");
    let rel = ".agents/skills/c#/SKILL.md";
    let full = root.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let bytes = b"---\nname: csharp\ndescription: C# rules\n---\nBody\n";
    fs::write(&full, bytes).unwrap();

    let team_desired = vec![DesiredInjection {
        component_id: "csharp".into(),
        source_id: "src".into(),
        source_url: String::new(),
        commit_sha: None,
        risk_tier: RiskTier::Tier0Declarative,
        mode: InjectionMode::TeamCommitted,
        target_rel_path: rel.into(),
        content: bytes.to_vec(),
        scope_paths: vec![],
    }];
    let r_team = apply_project_injection(
        &root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &team_desired,
        false,
    )
    .expect("apply");
    assert!(r_team.updated_lockfile.entries.is_empty());

    let mut overlay_desired = team_desired;
    overlay_desired[0].mode = InjectionMode::LocalOverlay;
    let r_overlay = apply_project_injection(
        &root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &overlay_desired,
        false,
    )
    .expect("apply overlay");
    assert!(r_overlay.excluded_overlay_paths.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn inject_paths_and_globs_escape_yaml_and_preserve_nested_keys() {
    let md = "---\nname: demo\nmetadata:\n  paths: nested\n---\nBody\n";
    let out = inject_paths_frontmatter(md, &["src/\"quoted\"/**".into()]);
    assert!(out.contains("  paths: nested"));
    assert!(out.contains("  - \"src/\\\"quoted\\\"/**\""));

    let mdc = "---\ndescription: rule\n---\nBody\n";
    let out_mdc = inject_cursor_mdc_globs(mdc, &["a: b".into()]);
    assert!(out_mdc.contains("globs: \"a: b\""));
}

#[cfg(unix)]
#[test]
fn manifest_and_lockfile_reject_symlinked_metadata_dir_and_dangling_lock() {
    use std::os::unix::fs::symlink;

    let base = temp_dir("pa_meta_symlink_base");
    let outside = base.join("outside");
    let project = base.join("project");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(&project).unwrap();
    symlink(&outside, project.join(".plugin-agent")).unwrap();

    assert!(load_manifest(&project).is_err());
    assert!(save_manifest(&project, &ProjectManifest::default()).is_err());
    assert!(load_lockfile(&project).is_err());
    assert!(save_lockfile(&project, &ProjectLockfile::default()).is_err());

    let project2 = base.join("project2");
    fs::create_dir_all(project2.join(".plugin-agent")).unwrap();
    symlink(
        outside.join("nonexistent.json"),
        project2.join(".plugin-agent/lock.json"),
    )
    .unwrap();
    assert!(load_lockfile(&project2).is_err());
    assert!(save_lockfile(&project2, &ProjectLockfile::default()).is_err());

    let _ = fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn git_info_exclude_rejects_symlinked_git_info_exclude_and_commondir() {
    use std::os::unix::fs::symlink;

    let base = temp_dir("pa_git_exclude_symlink");
    let outside = base.join("outside");
    fs::create_dir_all(&outside).unwrap();
    let outside_exclude = outside.join("exclude");
    fs::write(&outside_exclude, "keep\n").unwrap();

    // Case 1: symlinked .git
    let repo1 = base.join("repo1");
    fs::create_dir_all(&repo1).unwrap();
    symlink(&outside, repo1.join(".git")).unwrap();
    assert!(resolve_git_common_dir(&repo1).is_none());
    assert!(sync_git_info_exclude(&repo1, &["a".into()]).is_err());

    // Case 2: symlinked .git/info
    let repo2 = base.join("repo2");
    fs::create_dir_all(repo2.join(".git")).unwrap();
    symlink(&outside, repo2.join(".git/info")).unwrap();
    assert!(sync_git_info_exclude(&repo2, &["a".into()]).is_err());
    assert_eq!(fs::read_to_string(&outside_exclude).unwrap(), "keep\n");

    // Case 3: symlinked .git/info/exclude
    let repo3 = base.join("repo3");
    fs::create_dir_all(repo3.join(".git/info")).unwrap();
    symlink(&outside_exclude, repo3.join(".git/info/exclude")).unwrap();
    assert!(sync_git_info_exclude(&repo3, &["a".into()]).is_err());
    assert_eq!(fs::read_to_string(&outside_exclude).unwrap(), "keep\n");

    // Case 4: symlinked commondir in linked worktree
    let wt = base.join("wt");
    let wt_gitdir = base.join("wt-gitdir");
    fs::create_dir_all(&wt).unwrap();
    fs::create_dir_all(&wt_gitdir).unwrap();
    fs::write(
        wt.join(".git"),
        format!("gitdir: {}\n", wt_gitdir.display()),
    )
    .unwrap();
    let fake_common = base.join("fake-common");
    fs::write(&fake_common, format!("{}\n", outside.display())).unwrap();
    symlink(&fake_common, wt_gitdir.join("commondir")).unwrap();
    assert!(resolve_git_common_dir(&wt).is_none());
    assert!(sync_git_info_exclude(&wt, &["a".into()]).is_err());

    let _ = fs::remove_dir_all(&base);
}
