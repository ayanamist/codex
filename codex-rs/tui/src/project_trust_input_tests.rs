use super::*;
use crate::legacy_core::config::ProjectTrustFile;
use crate::legacy_core::config::ProjectTrustFileKind as Kind;
use pretty_assertions::assert_eq;

#[test]
fn project_trust_prompt_requires_workspace_content() -> Result<()> {
    run_embedded_tui_scenario("tui-project-trust-inputs", project_trust_inputs_scenario)
}

async fn project_trust_inputs_scenario() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().canonicalize()?;
    let codex_home = root.join("codex-home");
    let workspace = root.join("workspace");
    let cwd = workspace.join("nested");
    std::fs::create_dir(&codex_home)?;
    std::fs::write(
        codex_home.join("config.toml"),
        "project_doc_fallback_filenames = ['GUIDANCE.md']\nproject_root_markers = ['.test-project-root']\n",
    )?;
    std::fs::create_dir_all(&cwd)?;
    let config = ConfigBuilder::default()
        .codex_home(codex_home.clone())
        .harness_overrides(ConfigOverrides {
            cwd: Some(codex_home.clone()),
            ..ConfigOverrides::default()
        })
        .build()
        .await?;
    let app_server =
        AppServerClient::InProcess(crate::tests::start_test_embedded_app_server(config).await?);
    let requires_trust = async |scenario: &str, expected| -> Result<()> {
        for host in [ProjectTrustHost::Local, ProjectTrustHost::Remote] {
            let consent =
                read_remote_project_trust(app_server.request_handle(), &cwd, host).await?;
            assert_eq!(consent.is_some(), expected, "{scenario}");
        }
        Ok(())
    };
    let reported_files = async || -> Result<Vec<ProjectTrustFile>> {
        let config = ConfigBuilder::default()
            .codex_home(codex_home.clone())
            .harness_overrides(ConfigOverrides {
                cwd: Some(cwd.clone()),
                ..ConfigOverrides::default()
            })
            .build()
            .await?;
        Ok(config.local_project_trust_files().await)
    };
    requires_trust("ordinary directory", false).await?;
    assert!(reported_files().await?.is_empty());
    std::fs::write(
        cwd.join("AGENTS.md"),
        "Project instructions without a root marker.",
    )?;
    requires_trust("instructions without a project root", true).await?;
    assert_eq!(
        reported_files().await?,
        vec![ProjectTrustFile {
            kind: Kind::Instructions,
            path: cwd.join("AGENTS.md")
        }]
    );

    std::fs::create_dir_all(cwd.join(".codex/rules"))?;
    std::fs::write(cwd.join(".codex/config.toml"), "# no settings\n")?;
    std::fs::write(cwd.join(".codex/hooks.json"), r#"{"hooks":{}}"#)?;
    std::fs::write(cwd.join(".codex/rules/local.rules"), "# no rules\n")?;
    std::fs::write(cwd.join(".mcp.json"), r#"{"mcpServers":{}}"#)?;
    std::fs::write(cwd.join("AGENTS.override.md"), " \n")?;
    std::fs::write(
        workspace.join("GUIDANCE.md"),
        "Parent project instructions.",
    )?;
    requires_trust("empty inputs outside the parent project", false).await?;
    std::fs::remove_file(cwd.join("AGENTS.override.md"))?;
    std::fs::remove_file(cwd.join("AGENTS.md"))?;
    std::fs::create_dir(workspace.join(".git"))?;
    std::fs::write(workspace.join(".git/HEAD"), "ref: refs/heads/main\n")?;
    std::fs::write(workspace.join(".test-project-root"), "")?;
    requires_trust("parent instructions within the project", true).await?;
    assert_eq!(
        reported_files().await?,
        vec![ProjectTrustFile {
            kind: Kind::Instructions,
            path: workspace.join("GUIDANCE.md")
        }]
    );
    std::fs::remove_file(workspace.join("GUIDANCE.md"))?;
    requires_trust("project with empty config and instructions", false).await?;

    let skill_dir = cwd.join(".agents/skills/example");
    std::fs::create_dir_all(&skill_dir)?;
    requires_trust("empty skill directory", false).await?;
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: example\ndescription: A repository skill.\n---\n\nSkill instructions.",
    )?;
    requires_trust("repository skill", true).await?;
    assert_eq!(
        reported_files().await?,
        vec![ProjectTrustFile {
            kind: Kind::Skill,
            path: skill_dir.join("SKILL.md")
        }]
    );
    std::fs::remove_dir_all(cwd.join(".agents"))?;

    for (kind, path, contents) in [
        (
            Kind::Configuration,
            ".codex/config.toml",
            "developer_instructions = 'Follow project policy'",
        ),
        (
            Kind::Hook,
            ".codex/hooks.json",
            r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo hook"}]}]}}"#,
        ),
        (
            Kind::CommandRule,
            ".codex/rules/local.rules",
            r#"prefix_rule(pattern=["echo"], decision="allow")"#,
        ),
        (
            Kind::Mcp,
            ".mcp.json",
            r#"{"mcpServers":{"local":{"command":"echo"}}}"#,
        ),
    ] {
        std::fs::write(cwd.join(path), contents)?;
        requires_trust(path, true).await?;
        assert_eq!(
            reported_files().await?,
            vec![ProjectTrustFile {
                kind,
                path: cwd.join(path)
            }]
        );
        std::fs::remove_file(cwd.join(path))?;
        requires_trust(path, false).await?;
    }
    std::fs::remove_dir_all(cwd.join(".codex"))?;
    requires_trust("plain Git repository", false).await?;
    std::fs::write(
        workspace.join("GUIDANCE.md"),
        "Parent project instructions.",
    )?;
    write_trusted_project(app_server.request_handle(), &workspace).await?;
    requires_trust("already trusted project", false).await?;
    app_server.shutdown().await?;
    Ok(())
}
