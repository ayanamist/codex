//! Recover child ownership lost when the Unix updater replaces its process image.

use anyhow::Context;

// Call once at updater startup, before it launches any Tokio-managed children.
// PID files can already name a replacement daemon, so they cannot enumerate
// everything inherited from the previous process image.
pub(super) fn reap() -> anyhow::Result<()> {
    let probe = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid="])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .context("failed to enumerate inherited updater children")?;
    let probe_pid = probe.id();
    let output = probe.wait_with_output()?;
    anyhow::ensure!(output.status.success(), "failed to list updater children");
    let listing = String::from_utf8(output.stdout).context("invalid updater child listing")?;
    let mut children = Vec::new();
    for line in listing.lines() {
        let mut fields = line.split_whitespace();
        let pid: u32 = fields.next().context("missing child pid")?.parse()?;
        let parent: u32 = fields.next().context("missing parent pid")?.parse()?;
        if parent == std::process::id() && pid != probe_pid {
            let pid = libc::pid_t::try_from(pid).context("inherited child pid out of range")?;
            anyhow::ensure!(pid > 0, "invalid inherited child pid");
            children.push(pid);
        }
    }
    for pid in children {
        // Each inherited child gets its own blocking waiter: a live daemon
        // must not delay collection of older zombies. Never use waitpid(-1),
        // which could steal the exit status of a later Tokio-managed installer.
        std::thread::Builder::new()
            .name("codex-inherited-child".into())
            .spawn(move || {
                loop {
                    // SAFETY: pid is a positive PID from our startup child snapshot.
                    // waitpid can only collect our own children; it sends no signal.
                    if unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } != -1 {
                        break;
                    }
                    let error = std::io::Error::last_os_error();
                    if error.raw_os_error() == Some(libc::EINTR) {
                        continue;
                    }
                    // A concurrent lifecycle operation may already have reaped it.
                    if error.raw_os_error() != Some(libc::ECHILD) {
                        tracing::warn!(pid, %error, "failed to reap inherited updater child");
                    }
                    break;
                }
            })
            .context("failed to start inherited updater child waiter")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::CommandExt;
    use std::process::Command;
    use std::process::Stdio;
    use std::time::Duration;
    use std::time::Instant;

    const HELPER: &str = "update_loop::inherited_children::tests::reexec_child";
    const STATE: &str = "CODEX_TEST_INHERITED_CHILDREN";

    #[test]
    fn reexec_reaps_exited_and_running_children() {
        let state = tempfile::tempdir().expect("state directory");
        let output = Command::new(std::env::current_exe().expect("test binary"))
            .args(["--exact", HELPER, "--nocapture"])
            .env(STATE, state.path())
            .output()
            .expect("run isolated updater");
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn reexec_child() {
        let Some(state) = std::env::var_os(STATE) else {
            return;
        };
        let state = std::path::PathBuf::from(state);
        let record = state.join("children");
        if !record.exists() {
            let exited = Command::new("sh")
                .args(["-c", "exit 0"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn exited daemon");
            let running = Command::new("sh")
                .args(["-c", "read line"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn running daemon");
            // Keep the pipe open across exec so the second daemon exits only
            // after its new parent has installed the inherited-child reaper.
            use std::os::fd::AsRawFd;
            let input = running.stdin.as_ref().expect("daemon stdin");
            let fd = input.as_raw_fd();
            // SAFETY: fd is our valid pipe descriptor; clearing CLOEXEC only
            // affects this isolated helper's subsequent exec.
            assert_ne!(unsafe { libc::fcntl(fd, libc::F_SETFD, 0) }, -1);
            std::fs::write(&record, format!("{} {} {fd}", exited.id(), running.id()))
                .expect("record inherited children");
            wait_for_zombie(exited.id());
            let err = Command::new(std::env::current_exe().expect("test binary"))
                .args(["--exact", HELPER, "--nocapture"])
                .exec();
            panic!("reexec failed: {err}");
        }
        let values: Vec<i32> = std::fs::read_to_string(&record)
            .expect("read children")
            .split_whitespace()
            .map(|value| value.parse().expect("child descriptor"))
            .collect();
        super::reap().expect("recover inherited children");
        // A new Tokio child must retain its own exit status. The reaper must
        // never wait for arbitrary children created after the startup snapshot.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let status = tokio::process::Command::new("sh")
                .args(["-c", "exit 7"])
                .status()
                .await
                .expect("wait for Tokio child");
            assert_eq!(status.code(), Some(7));
        });
        // SAFETY: this pipe descriptor was intentionally retained across exec.
        assert_eq!(unsafe { libc::close(values[2]) }, 0);
        for pid in &values[..2] {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
                // SAFETY: waitid observes only our child and does not reap it.
                let result = unsafe {
                    libc::waitid(
                        libc::P_PID,
                        *pid as libc::id_t,
                        info.as_mut_ptr(),
                        libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                    )
                };
                if result == -1 {
                    assert_eq!(
                        std::io::Error::last_os_error().raw_os_error(),
                        Some(libc::ECHILD)
                    );
                    break;
                }
                if Instant::now() >= deadline {
                    // Clean up before reporting the precise zombie symptom.
                    unsafe { libc::waitpid(*pid, std::ptr::null_mut(), 0) };
                    panic!("inherited daemon {pid} remained an unreaped zombie after exec");
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    fn wait_for_zombie(pid: u32) {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::zeroed();
            // SAFETY: writable storage; WNOWAIT preserves our exited child.
            assert_eq!(
                unsafe {
                    libc::waitid(
                        libc::P_PID,
                        pid,
                        info.as_mut_ptr(),
                        libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                    )
                },
                0
            );
            // SAFETY: successful waitid initialized siginfo; a reported exit
            // sets si_signo, while WNOHANG without an exit leaves it zero.
            if unsafe { info.assume_init().si_signo } != 0 {
                return;
            }
            assert!(Instant::now() < deadline, "daemon did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
