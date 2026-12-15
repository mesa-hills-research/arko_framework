//! Immutable audio and video snapshots. A saved message names a file in the
//! run's media store by its digest, never by the original path.

use crate::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Reference {
    sha256: String,
    mime_type: String,
    bytes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
}

#[derive(Debug)]
struct Snapshot {
    path: PathBuf,
    temporary: bool,
    // The shared file lock lasts until the last copy of a staged clip drops.
    lease: Option<File>,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        if self.temporary {
            // Close our handle before deleting the file on Windows.
            drop(self.lease.take());
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// A recording backed by a private file. Clones share the file. Use
/// [`crate::image_store::with_image_store`] with a recording directory to
/// save and restore conversations. JSON holds the digest, size, type, and
/// the ID of the tool call that returned the recording, if any.
#[derive(Debug, Clone)]
pub struct Recording {
    reference: Reference,
    source: Option<Arc<Snapshot>>,
}

impl PartialEq for Recording {
    fn eq(&self, other: &Self) -> bool {
        self.reference == other.reference
    }
}
impl Eq for Recording {}

fn temporary(dir: &Path) -> io::Result<(Snapshot, File)> {
    let path = dir.join(format!("arko-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.create_new(true).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&path)?;
    Ok((
        Snapshot {
            path,
            temporary: true,
            lease: None,
        },
        file,
    ))
}

/// Only sweep Arko's private folder. The shared temporary directory can
/// hold unrelated files, even ones with the same names.
fn stage_in(parent: &Path) -> io::Result<(Snapshot, File)> {
    #[cfg(unix)]
    let (dir, uid, builder) = {
        use std::os::unix::fs::DirBuilderExt;
        // SAFETY: geteuid has no arguments or preconditions.
        let uid = unsafe { nix::libc::geteuid() };
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        (parent.join(format!("arko-recordings-{uid}")), uid, builder)
    };
    #[cfg(not(unix))]
    let (dir, builder) = (parent.join("arko-recordings"), fs::DirBuilder::new());
    if let Err(error) = builder.create(&dir)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    let metadata = dir.symlink_metadata()?;
    if !metadata.is_dir() {
        return Err(io::Error::other("The recording folder isn't a directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::other("The recording folder isn't private"));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("The recording folder is a reparse point"));
        }
    }
    remove_abandoned(&dir);
    let (snapshot, file) = temporary(&dir)?;
    file.try_lock()?;
    Ok((snapshot, file))
}

fn remove_abandoned(dir: &Path) {
    const DAY: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
    let Ok(files) = fs::read_dir(dir) else { return };
    for entry in files.flatten() {
        let name = entry.file_name();
        let Some(id) = name
            .to_str()
            .and_then(|s| s.strip_prefix("arko-"))
            .and_then(|s| s.strip_suffix(".tmp"))
        else {
            continue;
        };
        if !uuid::Uuid::parse_str(id)
            .is_ok_and(|uuid| uuid.get_version_num() == 4 && uuid.to_string() == id)
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file()
            || !meta
                .modified()
                .ok()
                .and_then(|time| time.elapsed().ok())
                .is_some_and(|age| age >= DAY)
        {
            continue;
        }
        if let Ok(file) = OpenOptions::new().write(true).open(entry.path())
            && file.try_lock().is_ok()
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

// Linux often mounts /tmp in RAM. Prefer a disk-backed file and put it
// beside the stored recordings when the caller already has a run open.
fn staging_file() -> io::Result<(Snapshot, File)> {
    if let Some(dir) = store_dir() {
        fs::create_dir_all(&dir)?;
        return temporary(&dir);
    }
    #[cfg(target_os = "linux")]
    if let Ok(pair) = stage_in(Path::new("/var/tmp")) {
        return Ok(pair);
    }
    stage_in(&std::env::temp_dir())
}

fn store_dir() -> Option<PathBuf> {
    crate::image_store::current()?
        .recording_dir()
        .map(Path::to_owned)
}

impl Recording {
    /// Copies at most `limit` bytes to a private file and computes the digest.
    /// Returns an error if the input exceeds the limit. Blocks.
    pub fn from_reader(mut input: impl Read, mime_type: &str, limit: usize) -> io::Result<Self> {
        let (mut source, mut file) = staging_file()?;
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        let mut bytes = 0;
        loop {
            let n = input.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            if n > limit - bytes {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Recording exceeds the file limit",
                ));
            }
            bytes += n;
            hash.update(&buffer[..n]);
            file.write_all(&buffer[..n])?;
        }
        file.sync_all()?;
        if store_dir().is_none() {
            // Allow independent readers, including on Windows, while the
            // cleaner still needs an exclusive lock to remove this file.
            file.unlock()?;
            file.try_lock_shared()?;
            source.lease = Some(file);
        }
        Ok(Self {
            reference: Reference {
                sha256: format!("{:x}", hash.finalize()),
                mime_type: mime_type.to_owned(),
                bytes,
                tool_call_id: None,
            },
            source: Some(Arc::new(source)),
        })
    }

    /// Snapshots `bytes` in a private file. Blocks.
    pub fn from_bytes(bytes: &[u8], mime_type: &str) -> io::Result<Self> {
        Self::from_reader(bytes, mime_type, bytes.len())
    }

    pub fn len(&self) -> usize {
        self.reference.bytes
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Records the provider's call ID so an attachment sent after tool
    /// results can be matched to its own result, regardless of its label.
    pub fn set_tool_call_id(&mut self, call_id: &str) {
        self.reference.tool_call_id = Some(call_id.to_owned());
    }

    pub fn tool_call_id(&self) -> Option<&str> {
        self.reference.tool_call_id.as_deref()
    }

    pub fn mime_type(&self) -> &str {
        &self.reference.mime_type
    }
    pub fn sha256(&self) -> &str {
        &self.reference.sha256
    }

    /// Whether the recording has a local file. Opening it also checks the digest.
    pub fn is_available(&self) -> bool {
        self.path().is_ok_and(Path::is_file)
    }

    pub(crate) fn path(&self) -> io::Result<&Path> {
        self.source
            .as_ref()
            .map(|s| s.path.as_path())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "No recording store for this message",
                )
            })
    }

    fn verified(&self) -> io::Result<File> {
        let mut file = File::open(self.path()?)?;
        let changed = || io::Error::new(io::ErrorKind::InvalidData, "The recording has changed");
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() != self.len() as u64 {
            return Err(changed());
        }
        let mut hash = Sha256::new();
        io::copy(&mut (&mut file).take(self.len() as u64 + 1), &mut hash)?;
        if format!("{:x}", hash.finalize()) != self.sha256() {
            return Err(changed());
        }
        file.rewind()?;
        Ok(file)
    }

    /// Writes the verified recording to another store without loading it
    /// into memory. Blocks until the copy is complete.
    pub fn copy_to(&self, output: &mut impl Write) -> io::Result<()> {
        let mut file = self.verified()?.take(self.len() as u64 + 1);
        if io::copy(&mut file, output)? != self.len() as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Recording changed while copying",
            ));
        }
        Ok(())
    }

    /// Opens a fresh handle after verifying the recording's size and digest.
    pub async fn open(&self) -> Result<tokio::fs::File, Error> {
        let recording = self.clone();
        tokio::task::spawn_blocking(move || recording.verified())
            .await
            .map_err(|error| Error::ApiError(error.to_string()))?
            .map(tokio::fs::File::from_std)
            .map_err(|error| {
                Error::InvalidRequest(format!(
                    "Can't read the recording. {error}. Attach it again."
                ))
            })
    }

    /// Reads a recording for inline input. Prefer [`Self::open`] for uploads.
    pub async fn read(&self) -> Result<Vec<u8>, Error> {
        use tokio::io::AsyncReadExt;
        let mut file = self.open().await?.take(self.len() as u64 + 1);
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .await
            .map_err(|error| Error::InvalidRequest(error.to_string()))?;
        if bytes.len() != self.len() {
            return Err(Error::InvalidRequest(
                "Recording changed while reading.".into(),
            ));
        }
        Ok(bytes)
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        let path = dir.join(format!("{}.media", self.sha256()));
        if path.is_file() {
            return Ok(());
        }
        // A digest read without a store, or one whose file disappeared,
        // can still round-trip. A later store may have the original file.
        let Some(snapshot) = &self.source else {
            return Ok(());
        };
        let source = &snapshot.path;
        if !source.try_exists()? {
            return Ok(());
        }
        fs::create_dir_all(dir)?;
        if fs::hard_link(source, &path).is_ok() || path.is_file() {
            return Ok(());
        }
        // A store on another filesystem needs a copy. Publish it only after
        // the entire recording has reached disk.
        let copy = || {
            let (temp, mut output) = temporary(dir)?;
            self.copy_to(&mut output)?;
            output.sync_all()?;
            drop(output);
            fs::rename(&temp.path, &path)
                .or_else(|error| if path.is_file() { Ok(()) } else { Err(error) })
        };
        // Serde is synchronous. Give the scheduler this worker's tasks
        // before copying a large recording to a different filesystem.
        if tokio::runtime::Handle::try_current().is_ok_and(|handle| {
            handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
        }) {
            tokio::task::block_in_place(copy)
        } else {
            copy()
        }
    }
}

impl Serialize for Recording {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(dir) = store_dir() {
            self.save(&dir).map_err(serde::ser::Error::custom)?;
        }
        self.reference.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Recording {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let reference = Reference::deserialize(deserializer)?;
        if reference.sha256.len() != 64 || !reference.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(serde::de::Error::custom("Invalid recording digest"));
        }
        let source = store_dir().map(|dir| {
            Arc::new(Snapshot {
                path: dir.join(format!("{}.media", reference.sha256)),
                temporary: false,
                lease: None,
            })
        });
        Ok(Self { reference, source })
    }
}

#[test]
fn staging_only_reclaims_old_unlocked_recording_files() {
    use std::time::{Duration, SystemTime};
    let root = tempfile::tempdir().unwrap();
    let old = SystemTime::now() - Duration::from_secs(48 * 3600);
    let (orphan, file) = stage_in(root.path()).unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    let dir = orphan.path.parent().unwrap();
    let (active, file) = temporary(dir).unwrap();
    file.set_modified(old).unwrap();
    file.try_lock_shared().unwrap();
    let (recent, _file) = temporary(dir).unwrap();
    let other = dir.join("arko-unrelated.tmp");
    File::create(&other).unwrap().set_modified(old).unwrap();
    let (outside, outside_file) = temporary(root.path()).unwrap();
    outside_file.set_modified(old).unwrap();
    drop(outside_file);
    #[cfg(unix)]
    let link = {
        let path = dir.join(format!("arko-{}.tmp", uuid::Uuid::new_v4()));
        std::os::unix::fs::symlink(&other, &path).unwrap();
        path
    };
    let _next = stage_in(root.path()).unwrap();
    assert!(!orphan.path.exists());
    assert!(active.path.is_file());
    assert!(recent.path.is_file());
    assert!(other.is_file());
    assert!(outside.path.is_file());
    #[cfg(unix)]
    assert!(link.is_symlink());
}

#[cfg(unix)]
#[test]
fn staging_refuses_a_link_or_a_shared_directory() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempfile::tempdir().unwrap();
    let (clip, file) = stage_in(root.path()).unwrap();
    let dir = clip.path.parent().unwrap().to_owned();
    drop((clip, file));
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(stage_in(root.path()).is_err());
    fs::remove_dir(&dir).unwrap();
    let other = tempfile::tempdir().unwrap();
    symlink(other.path(), &dir).unwrap();
    assert!(stage_in(root.path()).is_err());
}

#[test]
fn a_staged_clip_stays_locked_until_the_last_copy_drops() {
    let original = Recording::from_bytes(b"clip", "audio/wav").unwrap();
    let copy = original.clone();
    let path = original.path().unwrap().to_owned();
    drop(original);
    let file = OpenOptions::new().write(true).open(&path).unwrap();
    assert!(matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock)));
    drop(file);
    let mut data = Vec::new();
    copy.copy_to(&mut data).unwrap();
    assert_eq!(data, b"clip");
    drop(copy);
    assert!(!path.exists());
}

#[test]
fn recordings_remember_their_own_call_without_changing_the_shared_file() {
    let original = Recording::from_bytes(b"clip", "video/mp4").unwrap();
    let mut result = original.clone();
    result.set_tool_call_id("read-1");
    assert_eq!(original.sha256(), result.sha256());
    assert_eq!(original.tool_call_id(), None);
    for file in [original, result] {
        let json = serde_json::to_value(&file).unwrap();
        assert_eq!(
            json.get("tool_call_id").is_some(),
            file.tool_call_id().is_some()
        );
        let restored = serde_json::from_value::<Recording>(json).unwrap();
        assert_eq!(restored.tool_call_id(), file.tool_call_id());
    }
}
