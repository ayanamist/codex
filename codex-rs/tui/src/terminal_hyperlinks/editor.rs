use super::SourceLocation;
use codex_config::types::UriBasedFileOpener;
use codex_terminal_detection::TerminalName;
use std::path::Path;
use url::Url;

#[cfg(not(test))]
static OPENER: std::sync::RwLock<UriBasedFileOpener> =
    std::sync::RwLock::new(UriBasedFileOpener::None);
#[cfg(test)]
thread_local! {
    static OPENER: std::cell::Cell<UriBasedFileOpener> = const { std::cell::Cell::new(UriBasedFileOpener::None) };
}

// Noctty reports TERM_PROGRAM=ghostty, including through WSL. Its Windows
// host rejects editor URI schemes, so Codex owns the modified click.
pub(crate) fn handles_editor_clicks() -> bool {
    handles_editor_clicks_for(
        codex_terminal_detection::terminal_info().name,
        cfg!(windows) || crate::terminal_capabilities::is_wsl_session(),
    )
}

fn handles_editor_clicks_for(terminal: TerminalName, windows_host: bool) -> bool {
    windows_host && terminal == TerminalName::Ghostty
}

pub(crate) fn set_file_opener(opener: UriBasedFileOpener) {
    set_terminal_opener(opener, handles_editor_clicks());
}

fn set_terminal_opener(opener: UriBasedFileOpener, internal: bool) {
    let opener = if internal {
        UriBasedFileOpener::None
    } else {
        opener
    };
    #[cfg(not(test))]
    {
        *OPENER
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = opener;
    }
    #[cfg(test)]
    OPENER.set(opener);
}

pub(super) fn destination(
    path: &str,
    cwd: Option<&Path>,
    location: Option<SourceLocation>,
) -> Option<String> {
    #[cfg(not(test))]
    let opener = *OPENER
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    #[cfg(test)]
    let opener = OPENER.get();
    let distro = std::env::var("WSL_DISTRO_NAME").ok();
    editor_uri(opener, path, cwd, location, distro.as_deref())
}

fn editor_uri(
    opener: UriBasedFileOpener,
    path: &str,
    cwd: Option<&Path>,
    location: Option<SourceLocation>,
    distro: Option<&str>,
) -> Option<String> {
    let scheme = match opener {
        UriBasedFileOpener::VsCode => "vscode",
        UriBasedFileOpener::VsCodeInsiders => "vscode-insiders",
        UriBasedFileOpener::Cursor => "cursor",
        UriBasedFileOpener::Windsurf => "windsurf",
        UriBasedFileOpener::None => return None,
    };
    if path.chars().any(char::is_control) {
        return None;
    }
    let path = cwd.unwrap_or_else(|| Path::new("")).join(path);
    let url = Url::from_file_path(path).ok()?;
    if url.has_host() {
        return None;
    }
    let mut target = match distro.filter(|name| !name.is_empty()) {
        Some(name) => {
            let mut base = Url::parse(&format!("{scheme}://vscode-remote")).ok()?;
            base.path_segments_mut().ok()?.push(&format!("wsl+{name}"));
            format!("{base}{}", url.path())
        }
        None => format!("{scheme}://file{}", url.path()),
    };
    if let Some(location) = location {
        target.push_str(&format!(":{}", location.start.line));
        if let Some(column) = location.start.column {
            target.push_str(&format!(":{column}"));
        }
    }
    super::sanitized_destination(&target)
}

#[cfg(all(test, unix))]
#[test]
fn editor_links_use_source_directory_and_location() {
    let cwd = Some(Path::new("/work tree"));
    let loc = Some(SourceLocation::single(12, Some(3)));
    assert_eq!(
        editor_uri(UriBasedFileOpener::VsCode, "src/a#b.rs", cwd, loc, None).as_deref(),
        Some("vscode://file/work%20tree/src/a%23b.rs:12:3")
    );
    assert_eq!(
        editor_uri(
            UriBasedFileOpener::Cursor,
            "/a.rs",
            cwd,
            loc,
            Some("Ubuntu")
        )
        .as_deref(),
        Some("cursor://vscode-remote/wsl+Ubuntu/a.rs:12:3")
    );
    assert_eq!(
        editor_uri(UriBasedFileOpener::None, "/a.rs", cwd, loc, None),
        None
    );
    assert_eq!(
        editor_uri(UriBasedFileOpener::VsCode, "a.rs", None, loc, None),
        None
    );
}

#[cfg(all(test, unix))]
#[test]
fn markdown_document_osc8_preserves_reader_navigation() {
    set_terminal_opener(
        UriBasedFileOpener::VsCode,
        handles_editor_clicks_for(TerminalName::VsCode, true),
    );
    let lines =
        crate::markdown_render::render_markdown_lines_with_width_cwd_and_hidden_link_destinations(
            "[source](src/main.rs#L42) and src/lib.rs:7-9",
            Some(80),
            Some(Path::new("/project")),
            &|_| true,
        );
    let output: String = lines
        .iter()
        .flat_map(super::decorate_spans)
        .map(|span| span.content.into_owned())
        .collect();
    assert!(output.contains("\x1b]8;;vscode://"));
    assert!(output.contains("/project/src/main.rs:42\x07source"));
    assert!(output.contains("/project/src/lib.rs:7\x07"));
    let link = &lines[0].hyperlinks[0];
    assert!(matches!(
        link.reader_destination(true),
        Some(super::ReaderLink::Document(_))
    ));
    assert_eq!(link.interaction_destination(), None);
    set_terminal_opener(
        UriBasedFileOpener::VsCode,
        handles_editor_clicks_for(TerminalName::Ghostty, false),
    );
    assert!(link.terminal_destination().is_some());
    set_terminal_opener(
        UriBasedFileOpener::VsCode,
        handles_editor_clicks_for(TerminalName::Ghostty, true),
    );
    assert_eq!(link.terminal_destination(), None);
    assert!(matches!(
        link.reader_destination(true),
        Some(super::ReaderLink::Document(_))
    ));
    set_file_opener(UriBasedFileOpener::None);
    assert_eq!(link.terminal_destination(), None);
}
