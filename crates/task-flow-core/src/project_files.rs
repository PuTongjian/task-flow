use super::*;
use serde::Serialize;
use std::io::Write;
use walkdir::WalkDir;

pub(super) const FILE_REFERENCE: &str = "task-flow:";

pub(super) fn validate_file_path(path: &str) -> Result<&Path> {
    let relative = relative_path(path)?;
    ensure!(
        path.split('/').all(|part| !part.is_empty() && part != ".")
            && !path.contains(['\0', '\r', '\n']),
        "无效项目文件路径 {path}"
    );
    Ok(relative)
}

#[derive(Serialize)]
pub(super) struct ProjectFiles {
    directory: PathBuf,
    files: Vec<String>,
}

#[derive(Serialize)]
pub(super) struct ProjectFile {
    text: String,
    sha256: String,
}

impl Core {
    pub(super) fn project_directory(&self, project_id: &str) -> Result<PathBuf> {
        ensure!(valid_id(project_id), "无效项目 ID {project_id}");
        let path = path_under(&self.home, &format!("projects/{project_id}"))?;
        ensure!(
            !path.exists() || path.canonicalize()? == path,
            "项目资料目录必须位于应用数据目录中"
        );
        Ok(path)
    }

    fn project_files_directory(&self, project_id: &str) -> Result<PathBuf> {
        let directory = self.project_directory(project_id)?.join("files");
        ensure!(
            !directory.exists() || directory.canonicalize()? == directory,
            "项目文件目录必须位于项目资料目录中"
        );
        Ok(directory)
    }

    pub(super) fn project_file_path(&self, project_id: &str, path: &str) -> Result<PathBuf> {
        validate_file_path(path)?;
        path_under(&self.project_files_directory(project_id)?, path)
    }

    pub(super) async fn project_files(&self, project_id: &str) -> Result<ProjectFiles> {
        self.project(project_id).await?;
        let directory = self.project_files_directory(project_id)?;
        let mut files = Vec::new();
        if directory.is_dir() {
            for entry in WalkDir::new(&directory).sort_by_file_name() {
                let entry = entry?;
                if entry.file_type().is_file() {
                    let relative = entry.path().strip_prefix(&directory)?;
                    if let Some(relative) = relative.to_str() {
                        let relative = relative.replace(std::path::MAIN_SEPARATOR, "/");
                        if validate_file_path(&relative).is_ok() {
                            files.push(relative);
                        }
                    }
                }
            }
        }
        Ok(ProjectFiles { directory, files })
    }

    pub(super) async fn project_file_read(
        &self,
        project_id: &str,
        path: &str,
    ) -> Result<ProjectFile> {
        self.project(project_id).await?;
        let text = fs::read_to_string(self.project_file_path(project_id, path)?)
            .with_context(|| format!("无法读取项目文件 {path}"))?;
        Ok(ProjectFile {
            sha256: hash(text.as_bytes()),
            text,
        })
    }

    pub(super) async fn project_file_write(
        &self,
        project_id: &str,
        path: &str,
        text: &str,
        expected_sha256: Option<&str>,
    ) -> Result<ProjectFile> {
        self.project(project_id).await?;
        validate_file_path(path)?;
        let directory = self.project_files_directory(project_id)?;
        let project = directory.parent().context("项目资料目录无效")?;
        fs::create_dir_all(project)?;
        let _lock = lock(project, "files.lock")?.context("项目文件正在保存，请重试")?;
        fs::create_dir_all(&directory)?;
        let destination = self.project_file_path(project_id, path)?;
        let current_hash = match fs::read(&destination) {
            Ok(bytes) => Some(hash(&bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        ensure!(
            current_hash.as_deref() == expected_sha256,
            "项目文件 {path} 已存在或内容已改变，请重新读取"
        );
        let parent = destination.parent().context("项目文件路径无效")?;
        fs::create_dir_all(parent)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(text.as_bytes())?;
        if expected_sha256.is_some() {
            temporary.persist(&destination)?;
        } else {
            temporary.persist_noclobber(&destination)?;
        }
        Ok(ProjectFile {
            sha256: hash(text.as_bytes()),
            text: text.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn managed_files_support_revision_checked_edits_and_document_sources() -> Result<()> {
        let data = tempfile::tempdir()?;
        let core = Core::open(data.path()).await?;
        let project = core.demo_project().await?;
        let project_id = &project.record.id;
        let path = "scope/requirements.md";
        let first = "# Requirement\n\n## Form\n\nValidate input.\n";
        let saved = core
            .project_file_write(project_id, path, first, None)
            .await?;
        assert_eq!(core.project_files(project_id).await?.files, vec![path]);
        assert_eq!(core.project_file_read(project_id, path).await?.text, first);
        assert!(
            core.project_file_write(project_id, path, "", None)
                .await
                .is_err()
        );
        assert!(
            core.project_file_write(project_id, "../other.md", "", None)
                .await
                .is_err()
        );
        assert!(
            core.project_file_read("foreign-project", path)
                .await
                .is_err()
        );

        let source = Source {
            path: format!("{FILE_REFERENCE}{path}"),
            heading: Some("Form".into()),
            sha256: None,
        };
        let (resolved, text) = core.document_read(project_id, &source).await?;
        assert_eq!(resolved.sha256.as_deref(), Some(saved.sha256.as_str()));
        assert!(text.contains("Validate input."));
        let replacement = "# Requirement\n\n## Form\n\nKeep numeric zero.\n";
        core.project_file_write(project_id, path, replacement, Some(&saved.sha256))
            .await?;
        assert!(
            core.project_file_write(project_id, path, "", Some(&saved.sha256))
                .await
                .is_err()
        );
        assert_eq!(
            core.project_file_read(project_id, path).await?.text,
            replacement
        );
        Ok(())
    }
}
