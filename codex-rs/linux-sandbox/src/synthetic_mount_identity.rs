//! Ownership records for synthetic mounts. Called under the mount registry lock.
use super::SyntheticMountTargetRegistration;
use super::remove_synthetic_mount_target;
use std::fs;
use std::fs::OpenOptions;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const SYNTHETIC_MOUNT_IDENTITY_FILE: &str = "identity.json";
const SYNTHETIC_MOUNT_IDENTITY_TEMP_FILE: &str = "identity.tmp";

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct SyntheticMountIdentity {
    device: u64,
    inode: u64,
    change_time: i64,
    change_time_nsec: i64,
}

impl SyntheticMountIdentity {
    fn from_metadata(metadata: &fs::Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            change_time: metadata.ctime(),
            change_time_nsec: metadata.ctime_nsec(),
        }
    }
}

pub(super) fn record(target: &crate::bwrap::SyntheticMountTarget, marker_dir: &Path) {
    if target.preserves_pre_existing_path() {
        return;
    }
    // Create before launching bwrap so a later run can prove which object we
    // own. A dead PID marker alone cannot distinguish a leak from user data
    // created or replaced after that helper died.
    let metadata = match target.kind() {
        crate::bwrap::SyntheticMountTargetKind::EmptyFile => OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target.path())
            .and_then(|file| file.metadata()),
        crate::bwrap::SyntheticMountTargetKind::EmptyDirectory => {
            fs::create_dir(target.path()).and_then(|()| fs::symlink_metadata(target.path()))
        }
    };
    let Ok(metadata) = metadata else {
        // Existing paths (including concurrent owners) must not be claimed.
        // Let bwrap handle other creation errors as it did before.
        return;
    };
    let identity = SyntheticMountIdentity::from_metadata(&metadata);
    let contents = serde_json::to_vec(&identity).expect("serialize synthetic mount identity");
    // A killed writer must not leave a partial identity that breaks later runs.
    let temporary_path = marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_TEMP_FILE);
    fs::write(&temporary_path, contents)
        .and_then(|()| {
            fs::rename(
                &temporary_path,
                marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_FILE),
            )
        })
        .unwrap_or_else(|err| {
            panic!(
                "failed to record synthetic bubblewrap mount identity {}: {err}",
                target.path().display()
            )
        });
}

fn read_synthetic_mount_identity(marker_dir: &Path) -> Option<SyntheticMountIdentity> {
    let path = marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_FILE);
    match fs::read(&path) {
        Ok(contents) => Some(serde_json::from_slice(&contents).unwrap_or_else(|err| {
            panic!(
                "failed to parse synthetic bubblewrap mount identity {}: {err}",
                path.display()
            )
        })),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => panic!(
            "failed to read synthetic bubblewrap mount identity {}: {err}",
            path.display()
        ),
    }
}

pub(super) fn cleanup(target: &SyntheticMountTargetRegistration) {
    let identity = read_synthetic_mount_identity(&target.marker_dir);
    remove_synthetic_mount_target(&target.target, identity.as_ref());
    for name in [
        SYNTHETIC_MOUNT_IDENTITY_FILE,
        SYNTHETIC_MOUNT_IDENTITY_TEMP_FILE,
    ] {
        match fs::remove_file(target.marker_dir.join(name)) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => panic!(
                "failed to remove synthetic bubblewrap mount identity {}: {err}",
                target.target.path().display()
            ),
        }
    }
}

pub(super) fn can_remove(
    target: &crate::bwrap::SyntheticMountTarget,
    identity: Option<&SyntheticMountIdentity>,
    metadata: &fs::Metadata,
) -> bool {
    // Keep the empty-object checks even with an identity match: timestamps on
    // some filesystems are too coarse to distinguish closely spaced writes.
    let matches_empty_target = match target.kind() {
        crate::bwrap::SyntheticMountTargetKind::EmptyFile => {
            metadata.file_type().is_file() && metadata.len() == 0
        }
        crate::bwrap::SyntheticMountTargetKind::EmptyDirectory => metadata.file_type().is_dir(),
    };
    if !matches_empty_target {
        return false;
    }
    match identity {
        Some(identity) => *identity == SyntheticMountIdentity::from_metadata(metadata),
        None => target.should_remove_after_bwrap(metadata),
    }
}

#[cfg(test)]
#[path = "synthetic_mount_identity_tests.rs"]
mod tests;
