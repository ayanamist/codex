use super::*;
use pretty_assertions::assert_eq;

fn rules_for_project(
    stack: &ConfigLayerStack,
    cwd: &std::path::Path,
    root: Option<&std::path::Path>,
) -> SkillConfigRules {
    let project = super::super::skill_project_for_cwd(stack, cwd, root);
    super::super::skill_config_rules_with_project(stack, project.as_ref())
}

#[test]
fn policy_overrides_merge_fields_across_global_project_and_session() {
    use codex_protocol::protocol::Product;
    use codex_skills::SkillPolicy;
    let home = TempDir::new().unwrap();
    let cwd = home.path().join("project");
    let key = toml::Value::String(cwd.display().to_string());
    let stack = stack(
        &home,
        &format!(
            r#"
[[skills.config]]
name = "demo"
enabled = false
policy = {{ allow_implicit_invocation = false, products = ["codex"] }}
[projects.{key}]
skills.config = [{{ name = "demo", enabled = true, policy = {{ allow_implicit_invocation = true }} }}]
"#
        ),
        r#"
[[skills.config]]
name = "demo"
policy = { products = [] }
"#,
    );
    let rules = rules_for_project(&stack, &cwd, None);
    let path = PathUri::from_abs_path(&cwd.join("SKILL.md").abs());
    let mut policy = Some(SkillPolicy {
        allow_implicit_invocation: Some(false),
        products: vec![Product::Chatgpt],
    });
    rules.apply_policy("demo", &path, &mut policy);
    assert_eq!(
        policy,
        Some(SkillPolicy {
            allow_implicit_invocation: Some(true),
            products: vec![]
        })
    );
    assert!(rules.resolve_disabled_paths([("demo", &path)]).is_empty());
    let other = rules_for_project(&stack, &home.path().join("other"), None);
    other.apply_policy("demo", &path, &mut policy);
    assert_eq!(
        policy.as_ref().unwrap().allow_implicit_invocation,
        Some(false)
    );
    assert!(
        other
            .resolve_disabled_paths([("demo", &path)])
            .contains(&path)
    );
}

#[test]
fn repeated_selectors_preserve_omitted_fields_and_mixed_selector_order() {
    use codex_protocol::protocol::Product;
    let home = TempDir::new().unwrap();
    let path = home.path().join("skills/demo/SKILL.md").abs();
    let quoted = toml::Value::String(path.display().to_string());
    let config = format!(
        r#"
[[skills.config]]
name = "demo"
enabled = false
policy = {{ allow_implicit_invocation = false, products = ["chatgpt"] }}
[[skills.config]]
path = {quoted}
policy = {{ products = ["codex"] }}
[[skills.config]]
name = "demo"
policy = {{ allow_implicit_invocation = true }}
"#
    );
    let rules = skill_config_rules_from_stack(&stack(&home, &config, ""));
    let path = PathUri::from_abs_path(&path);
    let mut policy = None;
    rules.apply_policy("demo", &path, &mut policy);
    let policy = policy.unwrap();
    assert_eq!(policy.allow_implicit_invocation, Some(true));
    assert_eq!(policy.products, vec![Product::Codex]);
    assert!(
        rules
            .resolve_disabled_paths([("demo", &path)])
            .contains(&path)
    );
    let mut untouched = None;
    rules.apply_policy(
        "other",
        &PathUri::from_abs_path(&home.path().join("other").abs()),
        &mut untouched,
    );
    assert_eq!(untouched, None);
}

#[test]
fn project_selection_reuses_cwd_then_repository_without_parent_inheritance() {
    let home = TempDir::new().unwrap();
    let root = home.path().join("repo");
    let cwd = root.join("src");
    let quote = |path: &std::path::Path| toml::Value::String(path.display().to_string());
    let root_key = quote(&root);
    let cwd_key = quote(&cwd);
    let parent_key = quote(home.path());
    let config = format!(
        r#"
[projects.{parent_key}]
skills.config = [{{ name = "parent", enabled = false }}]
[projects.{root_key}]
skills.config = [{{ name = "root", enabled = false }}]
[projects.{cwd_key}]
trust_level = "trusted"
"#
    );
    let config = stack(&home, &config, "");
    // An existing cwd entry is selected as a whole, even without skill rules.
    assert!(
        rules_for_project(&config, &cwd, Some(&root))
            .entries
            .is_empty()
    );
    let rules = rules_for_project(&config, &root.join("other"), Some(&root));
    assert_eq!(
        rules.entries[0].selector,
        SkillConfigRuleSelector::Name("root".into())
    );
    assert!(
        rules_for_project(&config, &home.path().join("unrelated"), None)
            .entries
            .is_empty()
    );
}

#[test]
fn policy_only_entries_inherit_enablement_and_other_policy_fields() {
    use codex_protocol::protocol::Product;
    use codex_skills::SkillPolicy;
    let home = TempDir::new().unwrap();
    let rules = skill_config_rules_from_stack(&stack(
        &home,
        r#"
[[skills.config]]
name = "demo"
policy = { allow_implicit_invocation = false }
"#,
        "",
    ));
    let path = PathUri::from_abs_path(&home.path().join("SKILL.md").abs());
    let mut policy = Some(SkillPolicy {
        allow_implicit_invocation: Some(true),
        products: vec![Product::Codex],
    });
    rules.apply_policy("demo", &path, &mut policy);
    assert_eq!(
        policy.unwrap(),
        SkillPolicy {
            allow_implicit_invocation: Some(false),
            products: vec![Product::Codex]
        }
    );
    assert!(rules.resolve_disabled_paths([("demo", &path)]).is_empty());
}

#[test]
fn invalid_policy_fields_and_types_are_rejected() {
    for config in [
        "name='demo'\npolicy={allow_implicit_invocation='false'}",
        "name='demo'\npolicy={products=['unknown-product']}",
        "name='demo'\npolicy={unknown_field=true}",
    ] {
        assert!(
            toml::from_str::<super::super::SkillConfig>(config).is_err(),
            "{config}"
        );
    }
}

#[cfg(unix)]
#[test]
fn project_selection_preserves_canonical_path_preference() {
    let home = TempDir::new().unwrap();
    let root = home.path().join("repo");
    std::fs::create_dir(&root).unwrap();
    let alias = home.path().join("alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    let root_key = toml::Value::String(root.display().to_string());
    let alias_key = toml::Value::String(alias.display().to_string());
    let config = stack(
        &home,
        &format!(
            r#"
[projects.{root_key}]
skills.config = [{{ name = "canonical", enabled = false }}]
[projects.{alias_key}]
skills.config = [{{ name = "alias", enabled = false }}]
"#
        ),
        "",
    );
    assert_eq!(
        rules_for_project(&config, &alias, None).entries[0].selector,
        SkillConfigRuleSelector::Name("canonical".into())
    );
}

#[test]
fn repeated_project_rules_across_layers_inherit_each_field() {
    use codex_protocol::protocol::Product;
    let home = TempDir::new().unwrap();
    let cwd = home.path().join("repo");
    let key = toml::Value::String(cwd.display().to_string());
    let config = stack(
        &home,
        &format!(
            r#"
[projects.{key}]
skills.config = [{{ name = "demo", enabled = false, policy = {{ products = ["codex"], allow_implicit_invocation = false }} }}]
"#
        ),
        &format!(
            r#"
[projects.{key}]
skills.config = [{{ name = "demo", policy = {{ allow_implicit_invocation = true }} }}]
"#
        ),
    );
    let rules = rules_for_project(&config, &cwd, None);
    let path = PathUri::from_abs_path(&cwd.join("SKILL.md").abs());
    let mut policy = None;
    rules.apply_policy("demo", &path, &mut policy);
    assert_eq!(
        policy.unwrap(),
        codex_skills::SkillPolicy {
            allow_implicit_invocation: Some(true),
            products: vec![Product::Codex]
        }
    );
    assert!(
        rules
            .resolve_disabled_paths([("demo", &path)])
            .contains(&path)
    );
}

#[test]
fn project_local_layers_do_not_supply_local_skill_overrides() {
    let home = TempDir::new().unwrap();
    let cwd = home.path().join("repo").abs();
    let key = toml::Value::String(cwd.display().to_string());
    let config = ConfigLayerStack::new(
        vec![
            user_layer(&home, ""),
            ConfigLayerEntry::new(
                ConfigLayerSource::Project {
                    dot_codex_folder: cwd.join(".codex"),
                },
                toml::from_str(&format!(
                    r#"
[[skills.config]]
name = "demo"
policy = {{ allow_implicit_invocation = false }}
[projects.{key}]
skills.config = [{{ name = "demo", enabled = false }}]
"#
                ))
                .unwrap(),
            ),
        ],
        Default::default(),
        ConfigRequirementsToml::default(),
    )
    .unwrap();
    assert!(
        rules_for_project(&config, cwd.as_path(), None)
            .entries
            .is_empty()
    );
}
