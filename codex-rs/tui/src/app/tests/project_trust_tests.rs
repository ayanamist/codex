use super::*;
use pretty_assertions::assert_eq;

#[tokio::test]
async fn inputless_git_repositories_use_writable_defaults_without_saving_trust() -> Result<()> {
    for empty_project_config in [false, true] {
        let home = tempfile::tempdir()?;
        let cwd = tempfile::tempdir()?;
        assert!(
            std::process::Command::new("git")
                .args(["init", "--quiet"])
                .current_dir(cwd.path())
                .status()?
                .success()
        );
        if empty_project_config {
            std::fs::create_dir(cwd.path().join(".codex"))?;
            std::fs::write(cwd.path().join(".codex/config.toml"), "")?;
        }
        let config_path = home.path().join("config.toml");
        std::fs::write(&config_path, "[windows]\nsandbox = \"unelevated\"\n")?;
        let overrides = ConfigOverrides {
            cwd: Some(cwd.path().to_path_buf()),
            ..Default::default()
        };
        let mut config = ConfigBuilder::default()
            .codex_home(home.path().to_path_buf())
            .loader_overrides(LoaderOverrides::without_managed_config_for_tests())
            .harness_overrides(overrides.clone())
            .build()
            .await?;
        assert!(!config.config_layer_stack.is_projectless());
        let mut server = crate::start_embedded_app_server_for_picker(&config).await?;
        assert!(
            crate::config_update::read_remote_project_trust(
                server.request_handle(),
                config.cwd.as_path(),
                crate::config_update::ProjectTrustHost::Local,
            )
            .await?
            .is_none()
        );
        let defaults = crate::config_update::read_effective_config_with_layers(
            &server.request_handle(),
            config.cwd.display().to_string(),
        )
        .await?;
        crate::app::startup::prepare_fresh_startup_config(
            &mut config,
            &server,
            &defaults,
            &[],
            &overrides,
            &EnvironmentManager::default_for_tests(),
        );
        assert_eq!(
            config.permissions.permission_profile(),
            &PermissionProfile::workspace_write()
        );
        assert!(matches!(
            config.permissions.approval_policy.value(),
            codex_protocol::protocol::AskForApproval::Granular(_)
        ));
        let started = server.start_thread(&config).await?;
        let policy = started
            .session
            .permission_profile
            .file_system_sandbox_policy();
        assert!(policy.can_write_local_path_with_cwd(cwd.path(), cwd.path()));
        assert!(!policy.can_write_local_path_with_cwd(&cwd.path().join(".git"), cwd.path()));
        assert!(!std::fs::read_to_string(config_path)?.contains("trust_level"));
        std::fs::write(cwd.path().join("AGENTS.md"), "New project instructions.")?;
        assert!(
            crate::config_update::read_remote_project_trust(
                server.request_handle(),
                config.cwd.as_path(),
                crate::config_update::ProjectTrustHost::Local,
            )
            .await?
            .is_some()
        );
        server.shutdown().await?;
    }
    Ok(())
}
