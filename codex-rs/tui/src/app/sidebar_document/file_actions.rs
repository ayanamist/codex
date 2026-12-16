//! Local editor and file-manager shortcuts for the focused file preview.
use super::*;

impl Document {
    pub(super) fn file_key(&self, key: KeyEvent, keymap: &RuntimeKeymap) -> bool {
        key.kind == KeyEventKind::Press
            && matches!(key.code, KeyCode::Char('o' | 'f'))
            && crate::key_hint::plain(key.code).is_press(key)
            && self.path_actions.scroll.is_none()
            && self.path_actions_available()
            && footer::key_available(keymap)(key.code)
    }
}

impl App {
    pub(super) async fn handle_document_file_key(
        &mut self,
        tui: &mut tui::Tui,
        server: &mut AppServerSession,
        key: KeyEvent,
    ) -> bool {
        if let Some(doc) = self.focused_document()
            && doc.backend == server.backend_id()
            && doc.file_key(key, &self.keymap)
        {
            let reveal = key.code == KeyCode::Char('f');
            let path = doc.path.clone();
            let location = doc.location;
            let DocumentSource::File { thread, .. } = doc.source else {
                return true;
            };
            let result = async {
                if server.thread_params_mode() != crate::ThreadParamsMode::Embedded {
                    return Err(eyre!("Opening server files locally is not supported"));
                }
                if reveal {
                    return opener::reveal(&path).await;
                }
                let cwd = self
                    .thread_cwd(thread)
                    .await
                    .or_else(|| {
                        (self.chat_widget.thread_id() == Some(thread))
                            .then(|| self.chat_widget.session_cwd().clone())
                    })
                    .ok_or_else(|| {
                        eyre!("The source conversation's working directory is unavailable")
                    })?;
                opener::open(self.local_settings.file_opener, &path, &cwd, location).await
            }
            .await;
            if let Err(error) = result {
                self.chat_widget.add_error_message(if reveal {
                    format!("Failed to reveal file in file manager: {error}")
                } else {
                    format!("Failed to open file in editor: {error}")
                });
            }
            tui.frame_requester().schedule_frame();
            return true;
        }
        false
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn file_shortcuts_only_own_idle_file_preview_presses() -> Result<()> {
        for shortcut in ['o', 'f'] {
            let thread = ThreadId::new();
            let mut doc = Document::new(
                DocumentSource::File {
                    thread,
                    original_path: AppServerPath::from_app_server("/tmp/preview.rs"),
                },
                PathUri::parse("file:///tmp/preview.rs")?,
                crate::backend_id::BackendId::new(),
                None,
                State::Loading(Instant::now()),
                DocumentAccess::User,
            );
            let keymap = RuntimeKeymap::defaults();
            let key = KeyEvent::from(KeyCode::Char(shortcut));
            assert!(doc.file_key(key, &keymap));
            for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
                assert!(!doc.file_key(KeyEvent { kind, ..key }, &keymap));
            }
            assert!(!doc.file_key(
                KeyEvent::new(KeyCode::Char(shortcut), KeyModifiers::CONTROL),
                &keymap
            ));
            doc.path_actions.scroll = Some(0);
            assert!(!doc.file_key(key, &keymap));
            doc.path_actions.scroll = None;
            doc.loaded(Ok(DocumentContent::Text("file contents".into())));
            assert!(doc.file_key(key, &keymap));
            let (view, cells) = doc.reader().unwrap();
            view.begin_select_mode(cells);
            assert!(!doc.file_key(key, &keymap));
            let (view, cells) = doc.reader().unwrap();
            view.end_selection(cells);
            view.begin_search();
            assert!(!doc.file_key(key, &keymap));
        }
        Ok(())
    }
}
