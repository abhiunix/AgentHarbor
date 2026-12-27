use crate::adapters::traits::*;
use crate::models::{AgentDefinition, CompositeId, Skill, UniversalCapability};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub struct ZcodeAdapter;

impl ZcodeAdapter {
    pub fn new() -> Self {
        Self
    }

    fn zcode_home() -> Result<PathBuf, String> {
        if let Some(value) = std::env::var_os("ZCODE_HOME") {
            if !value.is_empty() {
                let path = PathBuf::from(value);
                if path.is_absolute() {
                    return Ok(path);
                }
                return Err("ZCODE_HOME must be an absolute path".to_string());
            }
        }
        dirs::home_dir()
            .map(|home| home.join(".zcode"))
            .ok_or_else(|| "Unable to find the home directory".to_string())
    }

    fn is_global(options: Option<&serde_json::Value>) -> bool {
        options
            .and_then(|value| value.get("global"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    fn canonical_project(project_path: &Path) -> Result<PathBuf, String> {
        let project = dunce::canonicalize(project_path)
            .map_err(|error| format!("Failed to resolve the project path: {error}"))?;
        if !project.is_dir() {
            return Err("The project path is not a directory".to_string());
        }
        Ok(project)
    }

    fn checked_project_target(project_path: &Path, relative: &Path) -> Result<PathBuf, String> {
        let project = Self::canonical_project(project_path)?;
        let target = project.join(relative);
        let mut ancestor = target.as_path();
        while !ancestor.exists() {
            ancestor = ancestor
                .parent()
                .ok_or_else(|| "The project target has no existing parent".to_string())?;
        }
        let resolved = dunce::canonicalize(ancestor)
            .map_err(|error| format!("Failed to resolve the project target: {error}"))?;
        if !resolved.starts_with(&project) {
            return Err("The Zcode target is outside the selected project".to_string());
        }
        Ok(target)
    }

    fn rules_path(
        project_path: &Path,
        options: Option<&serde_json::Value>,
    ) -> Result<PathBuf, String> {
        if Self::is_global(options) {
            Ok(Self::zcode_home()?.join("AGENTS.md"))
        } else {
            Self::checked_project_target(project_path, Path::new("AGENTS.md"))
        }
    }

    fn skills_root(
        project_path: &Path,
        options: Option<&serde_json::Value>,
    ) -> Result<PathBuf, String> {
        if Self::is_global(options) {
            Ok(Self::zcode_home()?.join("skills"))
        } else {
            Self::checked_project_target(project_path, Path::new(".zcode/skills"))
        }
    }
}

fn safe_relative_path(path: &str) -> Result<PathBuf, String> {
    let path = Path::new(path);
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err("Skill file paths must be non-empty relative paths".to_string());
    }
    let mut safe = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => safe.push(value),
            _ => return Err(format!("Unsafe skill file path: {}", path.display())),
        }
    }
    Ok(safe)
}

fn skill_frontmatter(skill: &Skill) -> String {
    let mut frontmatter = String::from("---\n");
    frontmatter.push_str(&format!("name: {}\n", skill.name));
    frontmatter.push_str(&format!(
        "description: \"{}\"\n",
        skill.description.replace('"', "\\\"")
    ));
    if let Some(tools) = skill
        .allowed_tools
        .as_ref()
        .filter(|tools| !tools.is_empty())
    {
        frontmatter.push_str(&format!("allowed-tools: {}\n", tools.join(" ")));
    }
    frontmatter.push_str("metadata:\n");
    frontmatter.push_str(&format!("  author: {}\n", skill.author));
    frontmatter.push_str(&format!("  version: {}\n", skill.version));
    frontmatter.push_str("---\n");
    frontmatter
}

fn skill_body(skill: &Skill) -> &str {
    skill
        .files
        .iter()
        .find(|file| file.path.eq_ignore_ascii_case("SKILL.md"))
        .or_else(|| {
            skill
                .files
                .iter()
                .find(|file| file.path.to_ascii_lowercase().ends_with("/skill.md"))
        })
        .or_else(|| skill.files.first())
        .map(|file| file.content.as_str())
        .unwrap_or("")
}

fn validate_skills(capabilities: &[UniversalCapability]) -> Result<(), String> {
    for skill in capabilities
        .iter()
        .filter_map(|capability| match capability {
            UniversalCapability::Skill(skill) => Some(skill),
            _ => None,
        })
    {
        for file in &skill.files {
            safe_relative_path(&file.path)?;
        }
    }
    Ok(())
}

fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "Refusing to write through a symbolic link: {}",
                path.display()
            ));
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create {}: {error}", parent.display()))?;
    }
    crate::utils::paths::atomic_write_str(path, content)
        .map_err(|error| format!("Failed to write {}: {error}", path.display()))
}

fn skill_output_paths(root: &Path, skill: &Skill) -> Result<Vec<(PathBuf, String)>, String> {
    let folder = root.join(skill.id.artifact_name(&skill.name));
    let mut output = vec![(
        folder.join("SKILL.md"),
        format!("{}\n{}", skill_frontmatter(skill), skill_body(skill)),
    )];
    for file in &skill.files {
        if file.path.eq_ignore_ascii_case("SKILL.md")
            || file.path.to_ascii_lowercase().ends_with("/skill.md")
        {
            continue;
        }
        output.push((
            folder.join(safe_relative_path(&file.path)?),
            file.content.clone(),
        ));
    }
    Ok(output)
}

impl AgentAdapter for ZcodeAdapter {
    fn id(&self) -> &str {
        "zcode"
    }

    fn name(&self) -> &str {
        "Zcode"
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            mcp: false,
            rules: true,
            skills: true,
            hooks: false,
            plugins: false,
            agents: false,
            custom: false,
        }
    }

    fn detect(&self, project_path: &Path) -> bool {
        Self::zcode_home().is_ok_and(|path| path.is_dir()) || project_path.join(".zcode").is_dir()
    }

    fn read_config(&self, project_path: &Path) -> Result<AgentConfig, String> {
        let mut config = AgentConfig::default();
        let skills = Self::checked_project_target(project_path, Path::new(".zcode/skills"))?;
        if let Ok(entries) = fs::read_dir(skills) {
            for entry in entries.flatten() {
                if entry.path().join("SKILL.md").is_file() {
                    if let Some(name) = entry.file_name().to_str() {
                        config.skills.push(name.to_string());
                    }
                }
            }
        }
        Ok(config)
    }

    fn diff(
        &self,
        project_path: &Path,
        capabilities: &[UniversalCapability],
        _agents: &[AgentDefinition],
        options: Option<&serde_json::Value>,
    ) -> Result<Vec<ConfigDiffEntry>, String> {
        validate_skills(capabilities)?;
        let mut entries = Vec::new();
        let rules: Vec<_> = capabilities
            .iter()
            .filter_map(|capability| match capability {
                UniversalCapability::Rule(rule) => Some(rule),
                _ => None,
            })
            .collect();
        if !rules.is_empty() {
            let path = Self::rules_path(project_path, options)?;
            let current = path
                .is_file()
                .then(|| fs::read_to_string(&path))
                .transpose()
                .map_err(|error| format!("Failed to read {}: {error}", path.display()))?;
            let mut proposed = current.clone().unwrap_or_default();
            for rule in rules {
                proposed = crate::utils::rule_block::inject_rule(
                    &proposed,
                    &rule.id.to_string(),
                    &rule.name,
                    &rule.content,
                );
            }
            entries.push(ConfigDiffEntry {
                file_path: path,
                change_type: if current.is_some() {
                    ChangeType::Modify
                } else {
                    ChangeType::Add
                },
                current_content: current,
                proposed_content: proposed,
                merged_content: None,
            });
        }

        let root = Self::skills_root(project_path, options)?;
        for skill in capabilities
            .iter()
            .filter_map(|capability| match capability {
                UniversalCapability::Skill(skill) => Some(skill),
                _ => None,
            })
        {
            for (path, proposed) in skill_output_paths(&root, skill)? {
                let current = path
                    .is_file()
                    .then(|| fs::read_to_string(&path))
                    .transpose()
                    .map_err(|error| format!("Failed to read {}: {error}", path.display()))?;
                entries.push(ConfigDiffEntry {
                    file_path: path,
                    change_type: if current.is_some() {
                        ChangeType::Modify
                    } else {
                        ChangeType::Add
                    },
                    current_content: current,
                    proposed_content: proposed,
                    merged_content: None,
                });
            }
        }
        Ok(entries)
    }

    fn deploy(
        &self,
        project_path: &Path,
        capabilities: &[UniversalCapability],
        _agents: &[AgentDefinition],
        _strategy: DeployStrategy,
        options: Option<&serde_json::Value>,
    ) -> Result<DeployResult, String> {
        validate_skills(capabilities)?;
        let mut written = Vec::new();
        let rules: Vec<_> = capabilities
            .iter()
            .filter_map(|capability| match capability {
                UniversalCapability::Rule(rule) => Some(rule),
                _ => None,
            })
            .collect();
        if !rules.is_empty() {
            let path = Self::rules_path(project_path, options)?;
            let mut content = if path.is_file() {
                fs::read_to_string(&path)
                    .map_err(|error| format!("Failed to read {}: {error}", path.display()))?
            } else {
                String::new()
            };
            for rule in rules {
                content = crate::utils::rule_block::inject_rule(
                    &content,
                    &rule.id.to_string(),
                    &rule.name,
                    &rule.content,
                );
            }
            write_file(&path, &content)?;
            written.push(path);
        }

        let root = Self::skills_root(project_path, options)?;
        for skill in capabilities
            .iter()
            .filter_map(|capability| match capability {
                UniversalCapability::Skill(skill) => Some(skill),
                _ => None,
            })
        {
            for (path, content) in skill_output_paths(&root, skill)? {
                write_file(&path, &content)?;
                written.push(path);
            }
        }
        Ok(DeployResult::success(written))
    }

    fn remove(
        &self,
        project_path: &Path,
        capability_ids: &[CompositeId],
        _agent_ids: &[CompositeId],
    ) -> Result<RemoveResult, String> {
        let mut removed = Vec::new();
        let scopes = [
            (
                Self::checked_project_target(project_path, Path::new("AGENTS.md"))?,
                Self::checked_project_target(project_path, Path::new(".zcode/skills"))?,
            ),
            (
                Self::zcode_home()?.join("AGENTS.md"),
                Self::zcode_home()?.join("skills"),
            ),
        ];
        let ids: HashSet<_> = capability_ids.iter().map(ToString::to_string).collect();
        for (rules_path, skills_root) in scopes {
            if rules_path.is_file() {
                let original = fs::read_to_string(&rules_path)
                    .map_err(|error| format!("Failed to read {}: {error}", rules_path.display()))?;
                let mut updated = original.clone();
                for id in &ids {
                    updated = crate::utils::rule_block::remove_rule(&updated, id);
                }
                if updated != original {
                    write_file(&rules_path, &updated)?;
                    removed.push(rules_path.clone());
                }
            }
            if !skills_root.is_dir() {
                continue;
            }
            for id in capability_ids {
                for candidate in [id.artifact_name(&id.name), id.name.clone()] {
                    let path = skills_root.join(candidate);
                    let Ok(metadata) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    if metadata.file_type().is_symlink() {
                        fs::remove_file(&path).map_err(|error| {
                            format!("Failed to remove {}: {error}", path.display())
                        })?;
                    } else if metadata.is_dir() {
                        let resolved_root = dunce::canonicalize(&skills_root).map_err(|error| {
                            format!("Failed to resolve {}: {error}", skills_root.display())
                        })?;
                        let resolved = dunce::canonicalize(&path).map_err(|error| {
                            format!("Failed to resolve {}: {error}", path.display())
                        })?;
                        if !resolved.starts_with(&resolved_root) {
                            return Err(
                                "The skill folder is outside the Zcode skills root".to_string()
                            );
                        }
                        fs::remove_dir_all(&resolved).map_err(|error| {
                            format!("Failed to remove {}: {error}", path.display())
                        })?;
                    } else {
                        continue;
                    }
                    removed.push(path);
                }
            }
        }
        Ok(RemoveResult::success(removed))
    }

    fn managed_paths(&self, project_path: &Path) -> Vec<PathBuf> {
        [Path::new("AGENTS.md"), Path::new(".zcode/skills")]
            .into_iter()
            .filter_map(|relative| Self::checked_project_target(project_path, relative).ok())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_in_skill_path_is_rejected() {
        assert!(safe_relative_path("references/../../outside.txt").is_err());
    }

    #[test]
    fn safe_skill_path_is_retained() {
        assert_eq!(
            safe_relative_path("references/guide.md").unwrap(),
            PathBuf::from("references/guide.md")
        );
    }
}
