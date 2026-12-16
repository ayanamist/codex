//! Reproject plugin skills when the active project changes.
use super::PluginSkillInventory;
use super::ResolvedPluginSkills;
use super::contains_enabled_skill;
use codex_config::SkillConfigRules;
use codex_skills::SkillMetadata;
use std::collections::HashSet;

impl PluginSkillInventory {
    fn effective_skills(&self, rules: &SkillConfigRules) -> Vec<SkillMetadata> {
        let mut skills = self
            .skills
            .iter()
            .cloned()
            .filter_map(|mut skill| {
                rules.apply_policy(&skill.name, &skill.path_to_skills_md, &mut skill.policy);
                skill
                    .matches_product_restriction_for_product(self.restriction_product)
                    .then_some(skill)
            })
            .collect::<Vec<_>>();
        // Product policy can change which native skills shadow migrated commands.
        if let Some(root) = &self.migrated_command_root {
            let native_names = skills
                .iter()
                .filter(|skill| !skill.path_to_skills_md.starts_with(root))
                .map(|skill| skill.name.clone())
                .collect::<HashSet<_>>();
            skills.retain(|skill| {
                !skill.path_to_skills_md.starts_with(root) || !native_names.contains(&skill.name)
            });
        }
        skills
    }

    pub(crate) fn has_enabled_skills(&self, skill_config_rules: &SkillConfigRules) -> bool {
        let skills = self.effective_skills(skill_config_rules);
        contains_enabled_skill(
            &skills,
            &skill_config_rules.resolve_disabled_paths(
                skills
                    .iter()
                    .map(|skill| (skill.name.as_str(), &skill.path_to_skills_md)),
            ),
        )
    }

    pub(crate) fn resolve(self, skill_config_rules: &SkillConfigRules) -> ResolvedPluginSkills {
        let skills = self.effective_skills(skill_config_rules);
        let disabled_skill_paths = skill_config_rules.resolve_disabled_paths(
            skills
                .iter()
                .map(|skill| (skill.name.as_str(), &skill.path_to_skills_md)),
        );
        ResolvedPluginSkills {
            skills,
            disabled_skill_paths,
            had_errors: self.had_errors,
        }
    }
}

#[cfg(test)]
#[path = "plugin_skill_policy_tests.rs"]
mod tests;
