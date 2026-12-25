//! Relays bytes between the CLI's stdio and the app-server control socket.

#![deny(clippy::print_stdout)]

use std::io;
use std::path::Path;

use anyhow::Context;
use codex_uds::UnixStream;
use tokio::io::AsyncWriteExt;

/// Connects to the Unix Domain Socket at `socket_path` and relays data between
/// standard input/output and the socket.
pub(crate) async fn run(socket_path: &Path) -> anyhow::Result<()> {
    let stream = UnixStream::connect(socket_path)
        .await
        .with_context(|| format!("failed to connect to socket at {}", socket_path.display()))?;
    let (mut socket_reader, mut socket_writer) = tokio::io::split(stream);

    let copy_socket_to_stdout = async {
        let mut stdout = tokio::io::stdout();
        tokio::io::copy(&mut socket_reader, &mut stdout).await?;
        stdout.flush().await?;
        Ok(())
    };
    let copy_stdin_to_socket = async {
        let mut stdin = tokio::io::stdin();
        tokio::io::copy(&mut stdin, &mut socket_writer)
            .await
            .context("failed to copy data from stdin to socket")?;

        // The peer can close immediately after sending its response; in that
        // race, half-closing our write side can report NotConnected on some
        // platforms.
        if let Err(err) = socket_writer.shutdown().await
            && err.kind() != io::ErrorKind::NotConnected
        {
            return Err(err).context("failed to shutdown socket writer");
        }

        anyhow::Ok(())
    };

    tokio::try_join!(copy_stdin_to_socket, copy_socket_to_stdout)
        .context("failed to relay data between stdio and socket")?;

    Ok(())
}

// Classify the merged overrides, independent of argument order, aliases and
// whether the client used dotted keys or an inline features table.
fn launch_features(values: &[(String, toml::Value)]) -> Option<Vec<codex_features::Feature>> {
    let layer = codex_config::build_cli_overrides_layer(values);
    let root = layer.as_table()?;
    if root.is_empty() {
        return Some(Vec::new());
    }
    if root.len() != 1 {
        return None;
    }
    let mut features = Vec::new();
    for (name, value) in root.get("features")?.as_table()? {
        value.as_bool()?;
        let feature = codex_features::feature_for_key(name)?;
        // Auto-start controls discovery here, not the server's capabilities.
        if feature != codex_features::Feature::DaemonAutoStart
            && feature.stage() != codex_features::Stage::Removed
        {
            features.push(feature);
        }
    }
    Some(features)
}

// Stdio clients speak newline-delimited JSON. SSH uses run() above because
// its client already implements the WebSocket handshake and framing.
pub(super) async fn daemon_socket(
    overrides: &codex_utils_cli::CliConfigOverrides,
) -> anyhow::Result<Option<std::path::PathBuf>> {
    use codex_features::Feature;

    let values = overrides.parse_overrides().map_err(anyhow::Error::msg)?;
    let Some(features) = launch_features(&values) else {
        return Ok(None);
    };
    #[cfg(windows)]
    if codex_app_server_daemon::is_elevated()? {
        return Ok(None);
    }
    let config = codex_core::config::ConfigBuilder::default()
        .cli_overrides(values)
        .build()
        .await?;
    if codex_tui::uses_wsl_drvfs(config.codex_home.as_path()) {
        return Ok(None);
    }
    let socket = codex_app_server::app_server_control_socket_path(config.codex_home.as_path())?;
    if config.features.enabled(Feature::DaemonAutoStart) {
        // Like the TUI, keep saved feature settings intact. A CLI built outside
        // a package can still run privately when there is nothing to install.
        if let Err(err) =
            codex_app_server_daemon::start_with_features_classified(&Default::default()).await
        {
            #[cfg(windows)]
            if err
                .error
                .is::<codex_app_server_daemon::DetachedLaunchRestricted>()
            {
                return Ok(None);
            }
            if err.failure_reason() == "install"
                && codex_install_context::InstallContext::current()
                    .package_layout
                    .is_none()
                && !socket.as_path().try_exists()?
            {
                return Ok(None);
            }
            return Err(err.error);
        }
    } else if !socket.as_path().try_exists()? {
        return Ok(None);
    }
    let path = codex_app_server::verified_local_daemon_socket(socket.as_path())?.context(
        "could not verify the local daemon socket; use codex --no-daemon app-server for a private server",
    )?;
    if !config.features.enabled(Feature::DaemonAutoStart) {
        match tokio::time::timeout(
            std::time::Duration::from_secs(2),
            UnixStream::connect(path.as_path()),
        )
        .await?
        {
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(None);
            }
            result => drop(result?),
        }
    }
    if !features.is_empty() {
        // Use effective values after policy and CLI precedence have been applied.
        let expected = features
            .into_iter()
            .map(|feature| (feature.key(), config.features.enabled(feature)))
            .collect();
        codex_app_server_daemon::check_launch_features(path.as_path(), expected).await?;
    }
    Ok(Some(path.as_path().to_owned()))
}

pub(super) async fn bridge(path: &Path) -> anyhow::Result<()> {
    use std::io::BufRead;

    // Tokio stdin can block runtime shutdown indefinitely if the daemon exits
    // while Desktop still holds the pipe open. A dedicated reader can detach.
    let (tx, rx) = tokio::sync::mpsc::channel(1);
    std::thread::Builder::new()
        .name("app-server-stdin".into())
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                if tx.blocking_send(line).is_err() {
                    break;
                }
            }
        })?;
    codex_app_server_daemon::relay_stdio(path, rx, tokio::io::stdout()).await
}

#[cfg(test)]
mod tests {
    use super::launch_features;
    use codex_features::Feature;

    #[test]
    fn daemon_launch_accepts_feature_tables_but_not_process_settings() {
        let flags = toml::toml! {
            code_mode_host_output_truncation = true
            daemon_auto_start = false
        };
        let values = vec![("features".into(), toml::Value::Table(flags))];
        assert_eq!(
            launch_features(&values),
            Some(vec![Feature::CodeModeHostOutputTruncation])
        );
        let mut mixed = values;
        mixed.push(("log_dir".into(), toml::Value::String("/tmp".into())));
        assert!(launch_features(&mixed).is_none());
    }
}
