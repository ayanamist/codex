//! Resolve project policy against the executor's repository and identify trust inputs.
use super::HostSkillsLoadInput;
use super::HostSkillsService;
use crate::host_roots::resolve_skill_roots;
use codex_config::SkillConfigRules;
use codex_config::config_toml::ProjectConfig;
use codex_config::skill_config_rules_with_project;
use codex_config::skill_project_for_cwd;
use codex_exec_server::ExecutorFileSystem;
use codex_exec_server::FileSystemEnvironmentAccessor;
use codex_exec_server::LOCAL_FS;
use codex_protocol::protocol::SkillScope;
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_path_uri::PathUri;

impl HostSkillsLoadInput {
    /// Reuses the project selected during configuration loading, including its repository root.
    pub fn with_project_config(mut self, project: ProjectConfig) -> Self {
        self.project_config = Some(project);
        self
    }

    pub(super) fn config_rules(&self) -> SkillConfigRules {
        skill_config_rules_with_project(&self.config_layer_stack, self.project_config.as_ref())
    }

    pub(super) async fn for_executor(&self, fs: &dyn ExecutorFileSystem) -> Self {
        let mut input = self.clone();
        let has_project_skills = self
            .config_layer_stack
            .all_layers_low_to_high()
            .any(|layer| {
                matches!(
                    layer.name,
                    codex_config::ConfigLayerSource::User { .. }
                        | codex_config::ConfigLayerSource::SessionFlags
                ) && layer
                    .config
                    .get("projects")
                    .and_then(toml::Value::as_table)
                    .is_some_and(|projects| {
                        projects
                            .values()
                            .any(|project| project.get("skills").is_some())
                    })
            });
        if has_project_skills {
            let repo_root =
                codex_git_utils::resolve_root_git_project_for_trust(fs, &input.cwd).await;
            input.project_config = skill_project_for_cwd(
                &input.config_layer_stack,
                input.cwd.as_path(),
                repo_root.as_ref().map(AbsolutePathBuf::as_path),
            );
        }
        input
    }
}

impl HostSkillsService {
    /// Checks the local repository roots for a skill eligible for the model catalog.
    pub async fn has_repository_skills(&self, input: &HostSkillsLoadInput) -> bool {
        !self.repository_skill_sources(input).await.is_empty()
    }

    /// The files behind enabled repository skills that are eligible for the model catalog.
    pub async fn repository_skill_sources(&self, input: &HostSkillsLoadInput) -> Vec<PathUri> {
        let local = FileSystemEnvironmentAccessor::unrestricted(&LOCAL_FS);
        let roots = resolve_skill_roots(
            Some(&local),
            &local,
            &input.config_layer_stack,
            &input.cwd,
            Some(&local),
            /*plugin_skill_roots*/ Vec::new(),
            /*extra_skill_roots*/ Vec::new(),
            /*empty_remote_roots*/ None,
        )
        .await
        .into_iter()
        .filter(|root| root.scope == SkillScope::Repo)
        .collect();
        let outcome = self
            .build_skill_outcome(
                input,
                roots,
                &input.config_rules(),
                /*request_root_snapshots*/ None,
            )
            .await;
        outcome
            .skills
            .iter()
            .filter(|skill| skill.allows_implicit_invocation() && outcome.is_skill_enabled(skill))
            .map(|skill| skill.path_to_skills_md.clone())
            .collect()
    }
}
