// [LAYER: INFRASTRUCTURE]
use crate::plumbing::hash_and_math::now_ms;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::ffi::{CStr, CString};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRootId {
    pub dev: u64,
    pub ino: u64,
}

#[derive(Debug)]
pub enum ConfinedLeafState {
    Absent,
    RegularFile(fs::File, fs::Metadata),
    Directory,
    Symlink,
    Other,
}

#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "riscv64",
            target_arch = "aarch64",
            target_arch = "arm"
        )
    )
))]
pub(crate) mod posix_at {
    use std::os::raw::{c_char, c_int, c_uint, c_void};

    #[cfg(target_os = "macos")]
    pub const O_RDONLY: c_int = 0x0000;
    #[cfg(target_os = "macos")]
    pub const O_WRONLY: c_int = 0x0001;
    #[cfg(target_os = "macos")]
    pub const O_NONBLOCK: c_int = 0x0004;
    #[cfg(target_os = "macos")]
    pub const O_CREAT: c_int = 0x0200;
    #[cfg(target_os = "macos")]
    pub const O_EXCL: c_int = 0x0800;
    #[cfg(target_os = "macos")]
    pub const O_NOFOLLOW: c_int = 0x0100;
    #[cfg(target_os = "macos")]
    pub const O_DIRECTORY: c_int = 0x0010_0000;
    #[cfg(target_os = "macos")]
    pub const O_CLOEXEC: c_int = 0x0100_0000;
    #[cfg(target_os = "macos")]
    pub const AT_REMOVEDIR: c_int = 0x0080;
    #[cfg(target_os = "macos")]
    pub const ELOOP_ERRNO: c_int = 62;
    #[cfg(target_os = "macos")]
    pub const ENOTDIR_ERRNO: c_int = 20;
    #[cfg(target_os = "macos")]
    pub const ENOTEMPTY_ERRNO: c_int = 66;
    #[cfg(target_os = "macos")]
    pub const EEXIST_ERRNO: c_int = 17;

    #[cfg(target_os = "linux")]
    pub const O_RDONLY: c_int = 0x0000;
    #[cfg(target_os = "linux")]
    pub const O_WRONLY: c_int = 0x0001;
    #[cfg(target_os = "linux")]
    pub const O_NONBLOCK: c_int = 0x0800;
    #[cfg(target_os = "linux")]
    pub const O_CREAT: c_int = 0x0040;
    #[cfg(target_os = "linux")]
    pub const O_EXCL: c_int = 0x0080;
    #[cfg(target_os = "linux")]
    pub const O_CLOEXEC: c_int = 0x0008_0000;
    #[cfg(target_os = "linux")]
    pub const AT_REMOVEDIR: c_int = 0x0200;
    #[cfg(target_os = "linux")]
    pub const ELOOP_ERRNO: c_int = 40;
    #[cfg(target_os = "linux")]
    pub const ENOTDIR_ERRNO: c_int = 20;
    #[cfg(target_os = "linux")]
    pub const ENOTEMPTY_ERRNO: c_int = 39;
    #[cfg(target_os = "linux")]
    pub const EEXIST_ERRNO: c_int = 17;
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "x86", target_arch = "riscv64")
    ))]
    pub const O_DIRECTORY: c_int = 0x0001_0000;
    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "x86", target_arch = "riscv64")
    ))]
    pub const O_NOFOLLOW: c_int = 0x0002_0000;
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    pub const O_DIRECTORY: c_int = 0x0000_4000;
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    pub const O_NOFOLLOW: c_int = 0x0000_8000;

    #[cfg(target_os = "macos")]
    #[repr(C)]
    pub struct Dirent {
        pub d_ino: u64,
        pub d_seekoff: u64,
        pub d_reclen: u16,
        pub d_namlen: u16,
        pub d_type: u8,
        pub d_name: [c_char; 1024],
    }

    #[cfg(target_os = "linux")]
    #[repr(C)]
    pub struct Dirent {
        pub d_ino: u64,
        pub d_off: i64,
        pub d_reclen: u16,
        pub d_type: u8,
        pub d_name: [c_char; 256],
    }

    extern "C" {
        pub fn open(path: *const c_char, oflag: c_int, ...) -> c_int;
        pub fn openat(dirfd: c_int, path: *const c_char, oflag: c_int, ...) -> c_int;
        pub fn mkdirat(dirfd: c_int, path: *const c_char, mode: c_uint) -> c_int;
        pub fn renameat(
            olddirfd: c_int,
            oldpath: *const c_char,
            newdirfd: c_int,
            newpath: *const c_char,
        ) -> c_int;
        pub fn linkat(
            olddirfd: c_int,
            oldpath: *const c_char,
            newdirfd: c_int,
            newpath: *const c_char,
            flags: c_int,
        ) -> c_int;
        pub fn unlinkat(dirfd: c_int, path: *const c_char, flags: c_int) -> c_int;
        pub fn close(fd: c_int) -> c_int;
        #[cfg_attr(
            all(target_os = "macos", target_arch = "x86_64"),
            link_name = "fdopendir$INODE64"
        )]
        pub fn fdopendir(fd: c_int) -> *mut c_void;
        #[cfg_attr(
            all(target_os = "macos", target_arch = "x86_64"),
            link_name = "readdir$INODE64"
        )]
        #[cfg_attr(
            all(
                target_os = "linux",
                target_env = "gnu",
                any(target_arch = "x86", target_arch = "arm")
            ),
            link_name = "readdir64"
        )]
        pub fn readdir(dirp: *mut c_void) -> *mut Dirent;
        pub fn closedir(dirp: *mut c_void) -> c_int;
    }
}

/// Descriptor-pinned workspace directory handle enforcing kernel-level `*at` confinement.
/// Every traversal hop, directory walk (`fdopendir` + `readdir` + `openat`), file read, creation,
/// link, rename, unlink, rmdir, and fsync operates strictly relative to the pinned root FD and
/// verifies `st_dev == root_id.dev`, preventing symlink substitution, component swaps, traversal,
/// and mount-point escapes without re-resolving pathnames.
pub struct ConfinedWorkspaceDir {
    pub(crate) root_file: fs::File,
    pub(crate) root_id: WorkspaceRootId,
    root_path: PathBuf,
}

impl ConfinedWorkspaceDir {
    pub fn root_id(&self) -> WorkspaceRootId {
        self.root_id
    }
    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    /// Re-verifies that `self.root_path` still resolves to the pinned `(dev, ino)` identity
    /// and matches an optional expected journal `WorkspaceRootId`.
    pub fn verify_root_identity(&self, expected: Option<WorkspaceRootId>) -> Result<(), String> {
        if let Some(exp) = expected {
            if self.root_id != exp {
                return Err(format!(
                    "CAS_WORKSPACE_IDENTITY_CHANGED: pinned root ({},{}) != journal ({},{})",
                    self.root_id.dev, self.root_id.ino, exp.dev, exp.ino
                ));
            }
        }
        let fresh = Self::open(&self.root_path)?;
        if fresh.root_id != self.root_id {
            return Err(format!(
                "CAS_WORKSPACE_IDENTITY_CHANGED: live root ({},{}) != pinned ({},{})",
                fresh.root_id.dev, fresh.root_id.ino, self.root_id.dev, self.root_id.ino
            ));
        }
        Ok(())
    }

    pub fn parse_rel_components(rel: &str) -> Result<Vec<String>, String> {
        if rel.is_empty() || rel.starts_with('/') || rel.contains('\0') || rel.contains('\\') {
            return Err(format!(
                "CAS_CONFINEMENT_INVALID_PATH: unsafe relative path '{rel}'"
            ));
        }
        let mut comps = Vec::new();
        for part in rel.split('/') {
            if part.is_empty() || part == "." || part == ".." {
                return Err(format!(
                    "CAS_CONFINEMENT_INVALID_PATH: unsafe component in '{rel}'"
                ));
            }
            comps.push(part.to_string());
        }
        Ok(comps)
    }

    pub fn allocate_root_temp_rel(prefix: &str) -> String {
        static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = TEMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let clean: String = prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(32)
            .collect();
        let tag = if clean.is_empty() { "obj" } else { &clean };
        format!(
            ".{tag}.heav3ns-cas-tmp-{}-{}-{seq}",
            std::process::id(),
            now_ms()
        )
    }

    /// Prunes empty parent directories of `rel_file` strictly within `ConfinedWorkspaceDir`
    /// using `unlinkat(..., AT_REMOVEDIR)`, recording every parent dir whose entries changed.
    pub fn prune_empty_parents_confined(
        &self,
        rel_file: &str,
        dirty_rel_dirs: &mut BTreeSet<String>,
    ) {
        let mut cur = match rel_file.rsplit_once('/') {
            Some((p, _)) => p.to_string(),
            None => return,
        };
        while !cur.is_empty() {
            if self.rmdir_confined(&cur).unwrap_or(false) {
                dirty_rel_dirs.remove(&cur);
                let parent = cur.rsplit_once('/').map_or("", |(p, _)| p).to_string();
                dirty_rel_dirs.insert(parent.clone());
                cur = parent;
            } else {
                break;
            }
        }
    }

    /// Reads a regular file strictly through descriptor-relative `inspect_leaf` up to `max_bytes`.
    pub fn read_regular_file_bounded(
        &self,
        rel: &str,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, String> {
        match self.inspect_leaf(rel)? {
            ConfinedLeafState::RegularFile(f, meta) => {
                if meta.len() > max_bytes {
                    return Ok(None);
                }
                let mut buf = Vec::with_capacity((meta.len() as usize).min(64 * 1024));
                f.take(max_bytes.saturating_add(1))
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("CAS_CONFINEMENT_READ_FAILED: '{rel}': {e}"))?;
                if buf.len() as u64 > max_bytes {
                    return Ok(None);
                }
                Ok(Some(buf))
            }
            ConfinedLeafState::Absent => Ok(None),
            ConfinedLeafState::Symlink => {
                Err(format!("CAS_CONFINEMENT_SYMLINK: refusing symlink '{rel}'"))
            }
            _ => Ok(None),
        }
    }

    /// Returns true if relative directory `rel_dir` currently exists as a real non-symlink directory
    /// on the workspace root's filesystem device.
    pub fn dir_exists_confined(&self, rel_dir: &str) -> Result<bool, String> {
        if rel_dir.is_empty() {
            return Ok(true);
        }
        match self.inspect_leaf(rel_dir) {
            Ok(ConfinedLeafState::Directory) => Ok(true),
            Ok(ConfinedLeafState::Absent) | Ok(ConfinedLeafState::RegularFile(_, _)) => Ok(false),
            Err(e) if e.contains("CAS_CONFINEMENT_NOTDIR") => Ok(false),
            Ok(ConfinedLeafState::Symlink) => Err(format!(
                "CAS_CONFINEMENT_SYMLINK: parent '{rel_dir}' is a symlink"
            )),
            Ok(ConfinedLeafState::Other) => Err(format!(
                "CAS_CONFINEMENT_NOTDIR: parent '{rel_dir}' is unsupported"
            )),
            Err(e) => Err(e),
        }
    }
}

#[cfg(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "riscv64",
            target_arch = "aarch64",
            target_arch = "arm"
        )
    )
))]
impl ConfinedWorkspaceDir {
    pub fn open(workspace_root: &Path) -> Result<Self, String> {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::MetadataExt;
        use std::os::unix::io::FromRawFd;

        let c_root = CString::new(workspace_root.as_os_str().as_bytes())
            .map_err(|_| "CAS_CONFINEMENT_INVALID_PATH: workspace root contains NUL".to_string())?;
        let flags =
            posix_at::O_RDONLY | posix_at::O_DIRECTORY | posix_at::O_NOFOLLOW | posix_at::O_CLOEXEC;
        let fd = unsafe { posix_at::open(c_root.as_ptr(), flags) };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!(
                "CAS_CONFINEMENT_ROOT_OPEN_FAILED: '{}': {err}",
                workspace_root.display()
            ));
        }
        let root_file = unsafe { fs::File::from_raw_fd(fd) };
        let meta = root_file
            .metadata()
            .map_err(|e| format!("CAS_CONFINEMENT_ROOT_STAT_FAILED: {e}"))?;
        if !meta.is_dir() {
            return Err("CAS_CONFINEMENT_NOT_DIR: workspace root is not a directory".to_string());
        }
        Ok(Self {
            root_file,
            root_id: WorkspaceRootId {
                dev: meta.dev(),
                ino: meta.ino(),
            },
            root_path: workspace_root.to_path_buf(),
        })
    }

    /// Descriptor-relative workspace tree walker using `openat(root_fd, ".")` + `fdopendir` + `readdir`
    /// + depth-first `openat(O_NOFOLLOW)`.
    /// - Uses a fresh independent open file description (`openat(root_fd, ".", O_DIRECTORY | O_CLOEXEC)`)
    ///   so repeated or concurrent walks on `&ConfinedWorkspaceDir` always start at offset 0.
    /// - Recurses depth-first one child directory FD at a time, strictly bounding open FDs to `<= max_depth + 2`
    ///   (immune to `EMFILE` even on 300+ sibling subdirectories under macOS default `RLIMIT_NOFILE = 256`).
    /// - Zero `fs::read_dir` calls, zero path re-resolution, zero symlink following, strict `st_dev == root_id.dev`.
    pub fn walk_regular_files_confined(
        &self,
        max_depth: usize,
        max_files: usize,
        max_blob_bytes: u64,
        skip_name: &dyn Fn(&str) -> bool,
        skip_rel: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<(String, u64)>, String> {
        use std::os::unix::io::AsRawFd;

        let dot = CString::new(".")
            .map_err(|_| "CAS_CONFINEMENT_INVALID_PATH: NUL in dot".to_string())?;
        let flags = posix_at::O_RDONLY | posix_at::O_DIRECTORY | posix_at::O_CLOEXEC;
        let fresh_fd = unsafe { posix_at::openat(self.root_file.as_raw_fd(), dot.as_ptr(), flags) };
        if fresh_fd < 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("CAS_CONFINEMENT_WALK_OPEN_FAILED: {err}"));
        }
        let mut out = Vec::new();
        self.walk_dir_fd_recursive(
            fresh_fd,
            "",
            0,
            max_depth,
            max_files,
            max_blob_bytes,
            skip_name,
            skip_rel,
            &mut out,
        )?;
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_dir_fd_recursive(
        &self,
        dir_fd: std::os::raw::c_int,
        rel_prefix: &str,
        depth: usize,
        max_depth: usize,
        max_files: usize,
        max_blob_bytes: u64,
        skip_name: &dyn Fn(&str) -> bool,
        skip_rel: &dyn Fn(&str) -> bool,
        out: &mut Vec<(String, u64)>,
    ) -> Result<(), String> {
        use std::os::unix::fs::MetadataExt;
        use std::os::unix::io::{FromRawFd, IntoRawFd};

        if depth > max_depth || out.len() >= max_files {
            unsafe {
                posix_at::close(dir_fd);
            }
            return Ok(());
        }
        // `fdopendir` takes ownership of `dir_fd` on success; on failure we close `dir_fd` ourselves.
        let dirp = unsafe { posix_at::fdopendir(dir_fd) };
        if dirp.is_null() {
            let err = std::io::Error::last_os_error();
            unsafe {
                posix_at::close(dir_fd);
            }
            return Err(format!(
                "CAS_CONFINEMENT_FDOPENDIR_FAILED: '{rel_prefix}': {err}"
            ));
        }
        let mut child_names: Vec<CString> = Vec::new();
        loop {
            let ent = unsafe { posix_at::readdir(dirp) };
            if ent.is_null() {
                break;
            }
            let name_c = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) };
            let Ok(name_str) = name_c.to_str() else {
                continue;
            };
            if name_str == "." || name_str == ".." || skip_name(name_str) {
                continue;
            }
            if let Ok(cs) = CString::new(name_str.as_bytes()) {
                child_names.push(cs);
            }
        }
        // Open and recurse depth-first ONE child directory FD at a time (bounded `<= max_depth + 2` FDs!)
        let child_flags =
            posix_at::O_RDONLY | posix_at::O_NOFOLLOW | posix_at::O_NONBLOCK | posix_at::O_CLOEXEC;
        let mut walk_res: Result<(), String> = Ok(());
        for c_name in child_names {
            if out.len() >= max_files {
                break;
            }
            let Ok(name_str) = c_name.to_str() else {
                continue;
            };
            let child_fd = unsafe { posix_at::openat(dir_fd, c_name.as_ptr(), child_flags) };
            if child_fd < 0 {
                let err = std::io::Error::last_os_error();
                let raw = err.raw_os_error().unwrap_or(0);
                // Expected benign skips: symlink (ELOOP), vanished (NotFound), unreadable entry (PermissionDenied).
                // Propagate resource/I/O errors (EMFILE, ENFILE, EIO) so subtrees are NEVER silently omitted!
                if raw == posix_at::ELOOP_ERRNO
                    || err.kind() == std::io::ErrorKind::NotFound
                    || err.kind() == std::io::ErrorKind::PermissionDenied
                {
                    continue;
                }
                walk_res = Err(format!(
                    "CAS_CONFINEMENT_WALK_OPENAT_FAILED: '{rel_prefix}/{name_str}': {err}"
                ));
                break;
            }
            let child_file = unsafe { fs::File::from_raw_fd(child_fd) };
            let Ok(meta) = child_file.metadata() else {
                continue;
            };
            if meta.dev() != self.root_id.dev {
                continue;
            }
            let rel = if rel_prefix.is_empty() {
                name_str.to_string()
            } else {
                format!("{rel_prefix}/{name_str}")
            };
            if meta.is_dir() {
                if depth < max_depth {
                    let sub_fd = child_file.into_raw_fd();
                    if let Err(e) = self.walk_dir_fd_recursive(
                        sub_fd,
                        &rel,
                        depth + 1,
                        max_depth,
                        max_files,
                        max_blob_bytes,
                        skip_name,
                        skip_rel,
                        out,
                    ) {
                        walk_res = Err(e);
                        break;
                    }
                }
            } else if meta.is_file() && meta.len() <= max_blob_bytes && !skip_rel(&rel) {
                out.push((rel, meta.len()));
            }
        }
        unsafe {
            posix_at::closedir(dirp);
        }
        walk_res
    }

    pub(crate) fn open_dir_chain(
        &self,
        dir_comps: &[String],
        create_missing: bool,
        mut created_dirs: Option<&mut Vec<String>>,
    ) -> Result<Option<fs::File>, String> {
        use std::os::unix::fs::MetadataExt;
        use std::os::unix::io::{AsRawFd, FromRawFd};

        if dir_comps.is_empty() {
            return Ok(None);
        }
        let mut cur_file: Option<fs::File> = None;
        let mut cur_rel = String::new();
        let dir_flags =
            posix_at::O_RDONLY | posix_at::O_DIRECTORY | posix_at::O_NOFOLLOW | posix_at::O_CLOEXEC;

        for comp in dir_comps {
            if !cur_rel.is_empty() {
                cur_rel.push('/');
            }
            cur_rel.push_str(comp);
            let c_comp = CString::new(comp.as_bytes())
                .map_err(|_| format!("CAS_CONFINEMENT_INVALID_PATH: NUL in '{comp}'"))?;
            let parent_fd = cur_file
                .as_ref()
                .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());

            let mut fd = unsafe { posix_at::openat(parent_fd, c_comp.as_ptr(), dir_flags) };
            if fd < 0 {
                let err = std::io::Error::last_os_error();
                if create_missing && err.kind() == std::io::ErrorKind::NotFound {
                    let rc = unsafe { posix_at::mkdirat(parent_fd, c_comp.as_ptr(), 0o755) };
                    if rc != 0 {
                        let mk_err = std::io::Error::last_os_error();
                        if mk_err.kind() != std::io::ErrorKind::AlreadyExists {
                            return Err(format!(
                                "CAS_CONFINEMENT_MKDIR_FAILED: '{cur_rel}': {mk_err}"
                            ));
                        }
                    } else if let Some(ref mut log) = created_dirs {
                        log.push(cur_rel.clone());
                    }
                    fd = unsafe { posix_at::openat(parent_fd, c_comp.as_ptr(), dir_flags) };
                }
                if fd < 0 {
                    let e2 = std::io::Error::last_os_error();
                    if e2.kind() == std::io::ErrorKind::NotFound {
                        return Err(format!("CAS_CONFINEMENT_ENOENT: '{cur_rel}' not found"));
                    }
                    let raw = e2.raw_os_error().unwrap_or(0);
                    if raw == posix_at::ELOOP_ERRNO {
                        return Err(format!(
                            "CAS_CONFINEMENT_SYMLINK: parent '{cur_rel}' is a symlink ({e2})"
                        ));
                    }
                    if raw == posix_at::ENOTDIR_ERRNO {
                        let probe = unsafe {
                            posix_at::openat(
                                parent_fd,
                                c_comp.as_ptr(),
                                posix_at::O_RDONLY
                                    | posix_at::O_NOFOLLOW
                                    | posix_at::O_NONBLOCK
                                    | posix_at::O_CLOEXEC,
                            )
                        };
                        if probe >= 0 {
                            let _ = unsafe { fs::File::from_raw_fd(probe) };
                        } else if std::io::Error::last_os_error().raw_os_error()
                            == Some(posix_at::ELOOP_ERRNO)
                        {
                            return Err(format!(
                                "CAS_CONFINEMENT_SYMLINK: parent '{cur_rel}' is a symlink"
                            ));
                        }
                        return Err(format!(
                            "CAS_CONFINEMENT_NOTDIR: parent '{cur_rel}' is not a directory ({e2})"
                        ));
                    }
                    return Err(format!("CAS_CONFINEMENT_OPENAT_FAILED: '{cur_rel}': {e2}"));
                }
            }
            let next_file = unsafe { fs::File::from_raw_fd(fd) };
            let meta = next_file
                .metadata()
                .map_err(|e| format!("CAS_CONFINEMENT_STAT_FAILED: '{cur_rel}': {e}"))?;
            if !meta.is_dir() {
                return Err(format!(
                    "CAS_CONFINEMENT_NOTDIR: '{cur_rel}' is not a directory"
                ));
            }
            if meta.dev() != self.root_id.dev {
                return Err(format!(
                    "CAS_MOUNT_BOUNDARY_CROSSED: '{cur_rel}' device {} != root {}",
                    meta.dev(),
                    self.root_id.dev
                ));
            }
            cur_file = Some(next_file);
        }
        Ok(cur_file)
    }
}

#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "riscv64",
            target_arch = "aarch64",
            target_arch = "arm"
        )
    )
)))]
impl ConfinedWorkspaceDir {
    pub fn open(_workspace_root: &Path) -> Result<Self, String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED: descriptor-relative workspace confinement requires macOS or supported Linux".to_string())
    }
    pub fn walk_regular_files_confined(
        &self,
        _d: usize,
        _f: usize,
        _b: u64,
        _sn: &dyn Fn(&str) -> bool,
        _sr: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<(String, u64)>, String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
}
