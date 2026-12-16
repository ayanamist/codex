use super::PluginsConfigInput;
use codex_config::SkillConfigRules;
use codex_config::skill_config_rules_with_project;

impl PluginsConfigInput {
    pub fn with_project_config(
        mut self,
        project: codex_config::config_toml::ProjectConfig,
    ) -> Self {
        self.project_config = Some(project);
        self
    }

    pub(crate) fn skill_config_rules(&self) -> SkillConfigRules {
        skill_config_rules_with_project(&self.config_layer_stack, self.project_config.as_ref())
    }
}
