//! Policy inputs that affect executor catalogs independently of discovery.
use crate::provider::SkillListQuery;
use codex_config::SkillConfigRules;
use codex_protocol::protocol::Product;
use codex_skills::EnvironmentSkillMetadata;
use codex_skills::SkillMetadata;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiscoveryProjection {
    rules: SkillConfigRules,
    include_plugin_descriptions: bool,
}

impl From<&SkillListQuery<'_>> for DiscoveryProjection {
    fn from(query: &SkillListQuery<'_>) -> Self {
        Self {
            rules: query.skill_config_rules.clone(),
            include_plugin_descriptions: query.include_plugin_descriptions,
        }
    }
}

/// A workspace may widen a product restriction. Apply its overrides before filtering.
pub(crate) fn apply_environment_policy(
    skill: &mut EnvironmentSkillMetadata,
    rules: &SkillConfigRules,
    product: Option<Product>,
) -> bool {
    rules.apply_policy(&skill.name, &skill.path_to_skills_md, &mut skill.policy);
    skill.matches_product_restriction(product)
}

/// Returns whether product filtering removed skills. Plugin inventories defer
/// filtering until their project is known, so both native and migrated skills survive.
pub(crate) fn apply_host_policy(
    skills: &mut Vec<SkillMetadata>,
    rules: &SkillConfigRules,
    product: Option<Product>,
    include_restricted: bool,
) -> bool {
    let before = skills.len();
    skills.retain_mut(|skill| {
        rules.apply_policy(&skill.name, &skill.path_to_skills_md, &mut skill.policy);
        include_restricted || skill.matches_product_restriction_for_product(product)
    });
    skills.len() != before
}
