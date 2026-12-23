//! Ownership records for synthetic mounts. Called under the mount registry lock.
use std::fs;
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

pub(super) fn record(marker_dir: &Path, metadata: &fs::Metadata) -> std::io::Result<()> {
    let identity = SyntheticMountIdentity::from_metadata(metadata);
    let contents = serde_json::to_vec(&identity)?;
    let temporary_path = marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_TEMP_FILE);
    super::write_marker(&temporary_path, &contents)?;
    fs::rename(
        temporary_path,
        marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_FILE),
    )
}

fn read_synthetic_mount_identity(marker_dir: &Path) -> Option<SyntheticMountIdentity> {
    let bytes = fs::read(marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(super) fn matches(marker_dir: &Path, metadata: &fs::Metadata) -> bool {
    read_synthetic_mount_identity(marker_dir)
        .is_some_and(|identity| identity == SyntheticMountIdentity::from_metadata(metadata))
}

pub(super) fn clear(marker_dir: &Path) {
    let _ = fs::remove_file(marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_FILE));
    let _ = fs::remove_file(marker_dir.join(SYNTHETIC_MOUNT_IDENTITY_TEMP_FILE));
}

#[cfg(test)]
#[path = "synthetic_mount_identity_tests.rs"]
mod tests;
