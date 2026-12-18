//! Open a preview using client preferences and the source conversation's workspace.

use crate::markdown_render::SourceLocation;
use codex_config::types::UriBasedFileOpener;
use codex_utils_path_uri::PathUri;
use color_eyre::eyre::Result;
use color_eyre::eyre::eyre;
use std::process::Stdio;

#[derive(Debug, PartialEq)]
struct Target {
    program: &'static str,
    args: Vec<String>,
}

fn target(
    opener: UriBasedFileOpener,
    path: &PathUri,
    cwd: &PathUri,
    location: Option<SourceLocation>,
) -> Result<Target> {
    let program = match opener {
        UriBasedFileOpener::VsCode => "code",
        UriBasedFileOpener::VsCodeInsiders => "code-insiders",
        UriBasedFileOpener::Cursor => "cursor",
        UriBasedFileOpener::Windsurf => "windsurf",
        UriBasedFileOpener::None => return Err(eyre!("file_opener is disabled")),
    };
    let suffix = location
        .map(|location| {
            let start = location.start;
            match start.column {
                Some(column) => format!(":{}:{column}", start.line),
                None => format!(":{}", start.line),
            }
        })
        .unwrap_or_default();
    // Keep the workspace as an explicit argument: current_dir alone does not tell the
    // editor which folder to open. Separate arguments preserve spaces and metacharacters.
    let file = path.to_abs_path()?.to_string_lossy().into_owned();
    let cwd = cwd.to_abs_path()?.to_string_lossy().into_owned();
    Ok(Target {
        program,
        args: vec![
            "--reuse-window".into(),
            cwd,
            "--goto".into(),
            format!("{file}{suffix}"),
        ],
    })
}

pub(super) async fn open(
    opener: UriBasedFileOpener,
    path: &PathUri,
    cwd: &PathUri,
    location: Option<SourceLocation>,
) -> Result<()> {
    let Target { program, args } = target(opener, path, cwd, location)?;
    // Resolve .cmd shims on Windows, as the composer external editor does.
    #[cfg(windows)]
    let program = which::which(program)?;
    let output = tokio::process::Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await?;
    if !output.status.success() {
        return Err(eyre!(
            "Editor exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

pub(super) struct Editor {
    pub(super) opener: UriBasedFileOpener,
    pub(super) cwd: PathUri,
    pub(super) location: Option<SourceLocation>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editors_receive_workspace_and_file_location_as_separate_arguments() -> Result<()> {
        let cwd = PathUri::from_host_native_path(std::env::current_dir()?)?;
        let path = cwd.join("docs/a b#$().rs")?;
        for (opener, program) in [
            (UriBasedFileOpener::VsCode, "code"),
            (UriBasedFileOpener::VsCodeInsiders, "code-insiders"),
            (UriBasedFileOpener::Cursor, "cursor"),
            (UriBasedFileOpener::Windsurf, "windsurf"),
        ] {
            assert_eq!(
                target(
                    opener,
                    &path,
                    &cwd,
                    Some(SourceLocation::single(12, Some(3)))
                )?,
                Target {
                    program,
                    args: vec![
                        "--reuse-window".into(),
                        cwd.to_abs_path()?.to_string_lossy().into_owned(),
                        "--goto".into(),
                        format!("{}:12:3", path.to_abs_path()?.display())
                    ],
                }
            );
        }
        Ok(())
    }

    #[test]
    fn none_is_disabled() -> Result<()> {
        let cwd = PathUri::from_host_native_path(std::env::current_dir()?)?;
        let path = cwd.join("file.rs")?;
        assert!(target(UriBasedFileOpener::None, &path, &cwd, None).is_err());
        Ok(())
    }
}
