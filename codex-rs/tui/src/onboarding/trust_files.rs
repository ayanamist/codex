//! Read-only inspection of the local files behind a folder trust prompt.

use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyEventKind;
use ratatui::buffer::Buffer;
use ratatui::layout::Constraint;
use ratatui::layout::Layout;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Widget;
use ratatui::widgets::Wrap;
use tokio::io::AsyncReadExt;

use super::trust_directory::TrustDirectorySelection;
use super::trust_directory::TrustDirectoryWidget;
use crate::bottom_pane::picker_option_row;
use crate::bottom_pane::render_menu_surface;
use crate::history_cell::sanitize_user_text;
use crate::legacy_core::config::ProjectTrustFile;
use crate::legacy_core::config::ProjectTrustFileKind;
use crate::render::renderable::Renderable as _;
use crate::text_formatting::center_truncate_path;

const PREVIEW_BYTES: usize = 128 * 1024;

#[derive(Default)]
pub(super) struct TrustFiles {
    pub(super) entries: Vec<ProjectTrustFile>,
    selected: usize,
    pending: bool,
    preview: Option<String>,
    row: usize,
    column: u16,
    visible_rows: Cell<usize>,
}

impl TrustFiles {
    pub(super) fn request_preview(&mut self, index: usize) {
        self.selected = index;
        self.pending = true;
    }

    pub(super) fn handle_preview_key(&mut self, event: KeyEvent) -> bool {
        let Some(preview) = &self.preview else {
            return false;
        };
        if event.modifiers.is_empty() && event.kind != KeyEventKind::Release {
            match event.code {
                KeyCode::Esc if event.kind == KeyEventKind::Press => self.preview = None,
                KeyCode::Up => self.row = self.row.saturating_sub(1),
                KeyCode::Down => {
                    self.row = (self.row + 1).min(preview.lines().count().saturating_sub(1))
                }
                KeyCode::PageUp => self.row = self.row.saturating_sub(self.visible_rows.get()),
                KeyCode::PageDown => {
                    self.row = (self.row + self.visible_rows.get())
                        .min(preview.lines().count().saturating_sub(1))
                }
                KeyCode::Left => self.column = self.column.saturating_sub(4),
                KeyCode::Right => self.column = self.column.saturating_add(4),
                KeyCode::Home => {
                    self.row = 0;
                    self.column = 0;
                }
                _ => {}
            }
        }
        true
    }

    pub(super) async fn open_pending(&mut self) {
        if std::mem::take(&mut self.pending) {
            self.row = 0;
            self.column = 0;
            self.preview = Some(
                match tokio::time::timeout(
                    Duration::from_secs(3),
                    read_preview(&self.entries[self.selected].path),
                )
                .await
                {
                    Ok(Ok(text)) => text,
                    Ok(Err(error)) => format!("Could not read the file: {error}"),
                    Err(_) => "Timed out reading the file.".to_string(),
                },
            );
        }
    }

    pub(super) fn render(
        &self,
        prompt: &TrustDirectoryWidget,
        area: Rect,
        buf: &mut Buffer,
    ) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        render_menu_surface(area, buf);
        if let Some(preview) = &self.preview {
            let [title, body, footer] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Min(0),
                Constraint::Length(1),
            ])
            .areas(area);
            let caption = display_path(&self.entries[self.selected].path, &prompt.trust_target);
            Paragraph::new(center_truncate_path(&caption, usize::from(title.width)).bold())
                .render(title, buf);
            self.visible_rows.set(usize::from(body.height));
            let lines = preview
                .lines()
                .skip(self.row)
                .take(usize::from(body.height))
                .map(Line::from)
                .collect::<Vec<_>>();
            Paragraph::new(lines)
                .scroll((0, self.column))
                .render(body, buf);
            Paragraph::new("↑↓ scroll · ←→ horizontal · Esc back".dim()).render(footer, buf);
            return true;
        }

        let target = display_path(&prompt.trust_target, Path::new(""));
        let path_width = usize::from(area.width.saturating_sub(19));
        let title_text = format!(
            "Trust this folder? {}",
            center_truncate_path(&target, path_width)
        );
        let mut disclosure = String::from(
            "Folder settings can run code automatically, subject to your permission settings. Trust will be saved.",
        );
        if prompt.cwd != prompt.trust_target {
            disclosure.push_str(" Trust applies to the repository root shown above.");
        }
        if let Some(error) = &prompt.error {
            disclosure.push('\n');
            disclosure.push_str(error);
        }
        let disclosure = Paragraph::new(disclosure).wrap(Wrap { trim: true });
        let disclosure_height = disclosure
            .desired_height(area.width)
            .min(area.height.saturating_sub(5));
        let [title, notice, body, trust, cancel, footer] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(disclosure_height),
            Constraint::Min(0),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(area);
        Paragraph::new(title_text.bold()).render(title, buf);
        disclosure.render(notice, buf);
        self.render_groups(prompt, body, buf);
        picker_option_row(
            0,
            "Trust and continue".to_string(),
            prompt.highlighted == TrustDirectorySelection::Trust,
        )
        .render(trust, buf);
        picker_option_row(
            1,
            prompt.cancel_label().to_string(),
            prompt.highlighted == TrustDirectorySelection::Quit,
        )
        .render(cancel, buf);
        Paragraph::new("↑↓ select · Enter open or confirm · Esc back".dim()).render(footer, buf);
        true
    }

    fn render_groups(&self, prompt: &TrustDirectoryWidget, area: Rect, buf: &mut Buffer) {
        let mut rows = Vec::new();
        let mut last_kind = None;
        let mut focused = None;
        for (index, entry) in self.entries.iter().enumerate() {
            if last_kind != Some(entry.kind) {
                rows.push((entry.kind, None));
                last_kind = Some(entry.kind);
            }
            if prompt.highlighted == TrustDirectorySelection::File(index) {
                focused = Some(rows.len());
            }
            rows.push((entry.kind, Some(index)));
        }
        let visible = usize::from(area.height);
        if visible == 0 {
            return;
        }
        let focus_row = focused.unwrap_or(rows.len() - 1);
        let mut start = (focus_row + 1).saturating_sub(visible);
        let category = if rows[start].1.is_some() && visible > 1 {
            start += 1;
            rows[start].1.map(|_| (rows[start].0, None))
        } else {
            None
        };
        for (row, (kind, file)) in category
            .into_iter()
            .chain(rows.into_iter().skip(start))
            .take(visible)
            .enumerate()
        {
            let line = if let Some(index) = file {
                let selected = prompt.highlighted == TrustDirectorySelection::File(index);
                let path = display_path(&self.entries[index].path, &prompt.trust_target);
                let text = center_truncate_path(&path, usize::from(area.width.saturating_sub(2)));
                let line = Line::from(format!("{} {text}", if selected { "›" } else { " " }));
                if selected { line.reversed() } else { line }
            } else {
                Line::from(kind_label(kind).bold())
            };
            Paragraph::new(line).render(Rect::new(area.x, area.y + row as u16, area.width, 1), buf);
        }
    }
}

fn kind_label(kind: ProjectTrustFileKind) -> &'static str {
    match kind {
        ProjectTrustFileKind::Instructions => "Project instructions",
        ProjectTrustFileKind::Skill => "Repository skills",
        ProjectTrustFileKind::Configuration => "Project configuration",
        ProjectTrustFileKind::Hook => "Hooks",
        ProjectTrustFileKind::Mcp => "MCP servers",
        ProjectTrustFileKind::CommandRule => "Command rules",
    }
}

fn display_path(path: &Path, root: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    sanitize_user_text(path.to_string_lossy()).replace(['\n', '\t'], " ")
}

async fn read_preview(path: &Path) -> std::io::Result<String> {
    use std::io::ErrorKind;

    if !tokio::fs::metadata(path).await?.is_file() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    let mut options = tokio::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NONBLOCK);
    let file = options.open(path).await?;
    if !file.metadata().await?.is_file() {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            "Expected a regular file",
        ));
    }
    let mut bytes = Vec::new();
    file.take((PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .await?;
    let truncated = bytes.len() > PREVIEW_BYTES;
    bytes.truncate(PREVIEW_BYTES);
    let mut text = sanitize_user_text(String::from_utf8_lossy(&bytes)).replace('\t', "    ");
    if truncated {
        text.push_str("\n\n[Preview truncated after 128 KiB]");
    }
    Ok(text)
}
