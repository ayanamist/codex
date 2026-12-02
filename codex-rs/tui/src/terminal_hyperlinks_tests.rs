use super::*;
use pretty_assertions::assert_eq;

#[test]
fn oversized_destinations_remain_plain_text() {
    let prefix = "https://example.com/";
    let destination = format!(
        "{prefix}{}",
        "a".repeat(MAX_HYPERLINK_DESTINATION_BYTES - prefix.len())
    );
    assert_eq!(web_destination(&destination), Some(destination.clone()));
    let oversized = format!("{destination}é");
    assert_eq!(web_destination(&oversized), None);
    assert_eq!(osc8_hyperlink(&oversized, "visible"), "visible");

    // Explicit Markdown links can reach the cell marker without bare-URL detection.
    let line = HyperlinkLine {
        source: None,
        line: Line::from("visible"),
        hyperlinks: vec![TerminalHyperlink::web(/*columns*/ 0..7, oversized)],
    };
    let mut buf = Buffer::with_lines(["visible"]);
    let expected = buf.clone();
    let area = buf.area;
    mark_buffer_hyperlinks(&mut buf, area, &[line], /*scroll_rows*/ 0);
    assert_eq!(buf, expected);
}

#[test]
fn discovers_many_web_urls_with_incremental_columns() {
    let destination = "https://x.io";
    let token = format!("👩‍💻 ({destination}).\u{2003}");
    let text = token.repeat(/*n*/ 50_000);
    let expected = (0..50_000)
        .map(|index| {
            let start = index * display_width(&token) + 4;
            TerminalHyperlink::web(start..start + destination.len(), destination.to_string())
        })
        .collect::<Vec<_>>();
    assert_eq!(web_links_in_text(&text), expected);
}

#[test]
fn trims_long_runs_of_unmatched_closing_delimiters() {
    let destination = "https://example.com/a_(b)[c]{d}<e>";
    let text = format!("{destination}{}", ")]}>".repeat(/*n*/ 50_000));
    assert_eq!(
        web_links_in_text(&text),
        vec![TerminalHyperlink::web(
            /*columns*/ 0..destination.len(),
            destination.to_string(),
        )]
    );
}

#[test]
fn decorated_hyperlinks_preserve_joined_emoji_columns() {
    let destination = "https://example.test/👩‍💻/path";
    let line = annotate_web_urls_in_line(Line::from(format!("👩‍💻 {destination} tail")));
    assert_eq!(
        decorate_spans(&line),
        vec![Span::from(format!(
            "👩‍💻 {} tail",
            osc8_hyperlink(destination, destination)
        ))]
    );
}

#[test]
fn source_wrapping_clips_a_cursor_sentinel_at_the_input_boundary() {
    let destination = "https://example.test/pull/9410";
    let text = format!("› [configuration editor]({destination})");
    let source = annotate_web_urls_in_line(Line::from(text.clone()));
    let mut wrapped = crate::wrapping::word_wrap_line_with_source(&source.line, text.len());
    wrapped.last_mut().expect("wrapped line").range.end += 1;
    let actual = remap_source_wrapped_line(&source, wrapped);
    let mut expected = source;
    expected.source = Some(LogicalLineSource::from_line(&expected.line));

    assert!(lines_with_sources_eq(&actual, &[expected]));
}

#[cfg(unix)]
#[test]
fn zed_file_links_use_native_urls_in_any_terminal() {
    for (opener, terminal) in [
        (UriBasedFileOpener::Auto, Some("Zed")),
        (UriBasedFileOpener::Zed, Some("Zed")),
        (UriBasedFileOpener::Zed, Some("vscode")),
        (UriBasedFileOpener::Zed, Some("tmux")),
        (UriBasedFileOpener::Zed, None),
    ] {
        let scheme = editor_scheme(opener, terminal).unwrap();
        assert_eq!(scheme, "file");
        let location = Some(SourceLocation {
            line: 42,
            column: 3,
        });
        let url = editor_file_url(scheme, "/repo/中文 Guide #1.md", location).unwrap();
        assert_eq!(
            url,
            "file:///repo/%E4%B8%AD%E6%96%87%20Guide%20%231.md:42:3"
        );
        assert!(matches_editor_file_url(&url, scheme));
        assert_eq!(
            editor_file_url(scheme, "/repo/main.rs", None).as_deref(),
            Some("file:///repo/main.rs")
        );
    }
}

#[test]
fn editor_file_url_matching_respects_the_configured_scheme() {
    assert!(matches_editor_file_url("file:///repo/main.rs:42:3", "file"));
    assert!(matches_editor_file_url(
        "vscode://file/repo/main.rs:42:3",
        "vscode"
    ));
    assert!(!matches_editor_file_url("file:///repo/main.rs", "vscode"));
    assert!(!matches_editor_file_url(
        "vscode://file/repo/main.rs",
        "file"
    ));
    assert!(!matches_editor_file_url(
        "file://server/share/main.rs",
        "file"
    ));
    assert!(!matches_editor_file_url("https://example.com", "file"));
}

#[test]
fn trusted_file_interactions_keep_their_original_handler() {
    let url = Url::from_file_path(std::env::temp_dir().join("viewer.html")).unwrap();
    let mut link = TerminalHyperlink::web(0..4, "https://codex.invalid/viewer".to_string());
    link.retarget_to_trusted_file(&url);
    let terminal = link.terminal_destination().unwrap();
    assert_eq!(link.interaction_destination(), Some(terminal.clone()));
    assert_eq!(
        link.reader_destination(false),
        Some(ReaderLink::External(terminal))
    );
}

#[cfg(unix)]
#[test]
fn zed_native_file_links_are_owned_by_the_terminal() {
    const TEST: &str =
        "terminal_hyperlinks::regression_tests::zed_native_file_links_are_owned_by_the_terminal";
    // Isolate the process-wide opener configuration from other TUI tests.
    if std::env::var_os("CODEX_TEST_NATIVE_FILE_LINK").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env("CODEX_TEST_NATIVE_FILE_LINK", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    configure_file_opener(UriBasedFileOpener::Zed);
    LOCAL_WORKSPACE.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::markdown_render::preferences::set_document_links(false);
    let file = FileLink {
        path: "/repo/中文 Guide #1.md".to_string(),
        location: Some(SourceLocation {
            line: 42,
            column: 3,
        }),
    };
    let link = TerminalHyperlink::document(0..5, file.clone());
    let url = "file:///repo/%E4%B8%AD%E6%96%87%20Guide%20%231.md:42:3";
    assert_eq!(link.terminal_destination().as_deref(), Some(url));
    let line = HyperlinkLine {
        line: Line::from("Guide"),
        hyperlinks: vec![link.clone()],
        source: None,
    };
    assert!(
        decorate_spans(&line)
            .iter()
            .any(|span| span.content.contains(url))
    );
    assert_eq!(link.interaction_destination(), None);
    assert_eq!(link.reader_destination(false), None);
    assert_eq!(
        link.reader_destination(true),
        Some(ReaderLink::Document(file))
    );

    let cells: Vec<std::sync::Arc<dyn crate::history_cell::HistoryCell>> =
        vec![std::sync::Arc::new(
            crate::history_cell::AgentMarkdownCell::new(
                "[Guide](/repo/main.rs:42:3)".into(),
                Path::new("/repo"),
            ),
        )];
    for modifiers in [
        crossterm::event::KeyModifiers::NONE,
        crossterm::event::KeyModifiers::CONTROL,
    ] {
        let mut view = crate::transcript_view::TranscriptView::default();
        let area = Rect::new(2, 1, 60, 8);
        view.render(area, &mut Buffer::empty(area), &cells);
        assert!(view.reader_link_at(4, 1).is_none());
        for kind in [
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
        ] {
            let action = view.handle_mouse(
                crossterm::event::MouseEvent {
                    kind,
                    column: 4,
                    row: 1,
                    modifiers,
                },
                &cells,
            );
            assert!(!matches!(
                action,
                Some(crate::transcript_view::ViewAction::OpenLink(_))
            ));
            view.render(area, &mut Buffer::empty(area), &cells);
        }
    }
}
