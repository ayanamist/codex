use super::ConfigRequestProcessor;
use super::Feature;
use codex_core::config::Config;
use codex_skills_extension::HostSkillsLoadInput;

impl ConfigRequestProcessor {
    pub(super) async fn has_project_trust_inputs(&self, config: &Config) -> bool {
        config.has_project_trust_inputs().await
            || !config.active_project.is_trusted()
                && config.include_skill_instructions
                && !config.features.enabled(Feature::SkipHostSkillDiscovery)
                && self
                    .thread_manager
                    .skills_service()
                    .has_repository_skills(
                        &HostSkillsLoadInput::new(
                            config.cwd.clone(),
                            /*effective_skill_roots*/ Vec::new(),
                            config.config_layer_stack.clone(),
                        )
                        .with_project_config(config.active_project.clone()),
                    )
                    .await
    }
}
