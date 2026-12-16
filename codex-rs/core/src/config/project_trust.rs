//! Inspect local project inputs before granting workspace trust.
use super::CONFIG_TOML_FILE;
use super::Config;
use codex_config::ConfigLayerEntry;
use codex_config::ConfigLayerSource;
use codex_exec_server::LOCAL_FS;
use codex_features::Feature;
use codex_utils_absolute_path::AbsolutePathBuf;
use std::path::PathBuf;

/// Why a local file is relevant to folder trust.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ProjectTrustFileKind {
    Instructions,
    Skill,
    Configuration,
    Hook,
    Mcp,
    CommandRule,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ProjectTrustFile {
    pub kind: ProjectTrustFileKind,
    pub path: PathBuf,
}

impl Config {
    /// Identifies local folder trust sources without loading them into a session.
    pub async fn local_project_trust_files(&self) -> Vec<ProjectTrustFile> {
        use ProjectTrustFileKind as Kind;

        let mut files = Vec::new();
        let mut add = |kind, path| files.push(ProjectTrustFile { kind, path });
        for layer in self.config_layer_stack.all_layers_high_to_low() {
            let ConfigLayerSource::Project { dot_codex_folder } = &layer.name else {
                continue;
            };
            if !layer.is_disabled() {
                continue;
            }
            let hooks_folder = layer.hooks_config_folder();
            if has_project_config_values(layer) {
                let config_path = dot_codex_folder.join(CONFIG_TOML_FILE);
                if hooks_folder
                    .as_ref()
                    .is_none_or(|folder| folder == dot_codex_folder)
                    || layer
                        .config
                        .as_table()
                        .is_some_and(|values| values.keys().any(|key| key != "hooks"))
                {
                    add(Kind::Configuration, config_path.to_path_buf());
                }
                if let Some(folder) = &hooks_folder
                    && folder != dot_codex_folder
                    && layer.config.get("hooks").is_some()
                {
                    add(Kind::Hook, folder.join(CONFIG_TOML_FILE).to_path_buf());
                }
            }
            if let Some(folder) = &hooks_folder
                && has_project_hooks(Some(folder)).await
            {
                add(Kind::Hook, folder.join("hooks.json").to_path_buf());
            }
            if !self
                .config_layer_stack
                .ignore_user_and_project_exec_policy_rules()
            {
                for path in crate::exec_policy::project_policy_sources(dot_codex_folder).await {
                    add(Kind::CommandRule, path);
                }
            }
            if let Some(dir) = dot_codex_folder.parent()
                && project_layer_has_mcp_servers(dot_codex_folder).await
            {
                add(Kind::Mcp, dir.join(".mcp.json").to_path_buf());
            }
        }
        if !self.active_project.is_trusted() {
            if let Ok(Some(docs)) = crate::agents_md::local_project_instructions(self).await {
                for path in docs.sources().filter_map(|path| path.to_abs_path().ok()) {
                    add(Kind::Instructions, path.into_path_buf());
                }
            }
            if self.include_skill_instructions
                && !self.features.enabled(Feature::SkipHostSkillDiscovery)
            {
                let service = codex_skills_extension::HostSkillsService::new(
                    self.codex_home.clone(),
                    /*bundled_skills_enabled*/ false,
                );
                let input = codex_skills_extension::HostSkillsLoadInput::new(
                    self.cwd.clone(),
                    /*effective_skill_roots*/ Vec::new(),
                    self.config_layer_stack.clone(),
                )
                .with_project_config(self.active_project.clone());
                let skills = service.repository_skill_sources(&input).await;
                for path in skills
                    .into_iter()
                    .filter_map(|path| path.to_abs_path().ok())
                {
                    add(Kind::Skill, path.into_path_buf());
                }
            }
        }
        files.sort_unstable();
        files.dedup();
        files
    }

    /// Whether this workspace has project instructions or settings to review before granting trust.
    pub async fn has_project_trust_inputs(&self) -> bool {
        self.has_project_config_to_trust().await
            || !self.active_project.is_trusted()
                && crate::agents_md::has_project_instructions(self)
                    .await
                    .unwrap_or(true)
    }

    /// Whether granting trust would enable project config, hooks, or command policies.
    pub async fn has_project_config_to_trust(&self) -> bool {
        for layer in self.config_layer_stack.all_layers_high_to_low() {
            if self.project_layer_needs_trust(layer).await {
                return true;
            }
        }
        false
    }

    /// Whether a disabled project layer can change session behavior if enabled.
    pub async fn project_layer_needs_trust(&self, layer: &ConfigLayerEntry) -> bool {
        let ConfigLayerSource::Project { dot_codex_folder } = &layer.name else {
            return false;
        };
        if !layer.is_disabled() {
            return false;
        }
        has_project_config_values(layer)
            || has_project_hooks(layer.hooks_config_folder().as_ref()).await
            || self.project_layer_has_rules(dot_codex_folder).await
            || project_layer_has_mcp_servers(dot_codex_folder).await
    }

    async fn project_layer_has_rules(&self, dot_codex_folder: &AbsolutePathBuf) -> bool {
        !self
            .config_layer_stack
            .ignore_user_and_project_exec_policy_rules()
            && crate::exec_policy::has_project_policy_files(dot_codex_folder).await
    }
}

fn has_project_config_values(layer: &ConfigLayerEntry) -> bool {
    layer
        .config
        .as_table()
        .is_some_and(|table| !table.is_empty())
}

async fn project_layer_has_mcp_servers(folder: &AbsolutePathBuf) -> bool {
    let Some(dir) = folder.parent() else {
        return false;
    };
    codex_config::loader::has_project_mcp_servers(LOCAL_FS.as_ref(), &dir)
        .await
        .unwrap_or(true)
}

async fn has_project_hooks(folder: Option<&AbsolutePathBuf>) -> bool {
    let Some(folder) = folder else {
        return false;
    };
    let path = folder.join("hooks.json");
    match tokio::fs::metadata(&path).await {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return false,
        Err(err) => return err.kind() != std::io::ErrorKind::NotFound,
    }
    match tokio::fs::read_to_string(&path).await {
        Ok(contents) => serde_json::from_str::<codex_config::HooksFile>(&contents)
            .is_ok_and(|file| file.hooks.handler_count() != 0),
        Err(err) => err.kind() != std::io::ErrorKind::NotFound,
    }
}
