// [LAYER: INFRASTRUCTURE]
//! Core POSIX kernel `openat` / `O_DIRECTORY` / `O_NOFOLLOW` anchor-walking primitives.
//!
//! Walks EVERY directory component from filesystem root `/` via `openat(O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)`
//! (normalizing only OS-owned macOS `/tmp` -> `/private/tmp` and `/var` -> `/private/var`), eliminating
//! `canonicalize()` TOCTOU windows, ancestor-symlink traversal, trailing `/.` POSIX `lstat` traps,
//! and leftover `O_NONBLOCK` flags on regular files.

#[cfg(not(unix))]
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Normalizes and validates a strictly relative path (no `..`, no root, no NUL bytes, no trailing `/` or `/.`).
pub fn normalize_confined_rel_path(rel: &Path) -> Result<PathBuf, String> {
    if rel.is_absolute() {
        return Err(format!(
            "CONFINED_PATH_ESCAPE: absolute path rejected '{}'",
            rel.display()
        ));
    }
    if path_has_trailing_slash_or_dot(rel) {
        return Err(format!(
            "CONFINED_INVALID_FILE_TARGET: trailing slash or dot rejected '{}'",
            rel.display()
        ));
    }
    let mut clean = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                if seg.to_string_lossy().contains('\0') {
                    return Err("CONFINED_PATH_ESCAPE: NUL byte rejected".to_string());
                }
                clean.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "CONFINED_PATH_ESCAPE: traversal rejected '{}'",
                    rel.display()
                ));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err("CONFINED_PATH_ESCAPE: empty relative path".to_string());
    }
    Ok(clean)
}

/// Returns `true` when raw path bytes end with `/` or `/.` (or equal `.`), which in POSIX
/// designate a directory rather than a regular file and cause `lstat` to dereference symlinks.
pub fn path_has_trailing_slash_or_dot(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let raw = path.as_os_str().as_bytes();
        raw.ends_with(b"/") || raw == b"." || raw.ends_with(b"/.")
    }
    #[cfg(not(unix))]
    {
        let s = path.to_string_lossy();
        s.ends_with('/') || s.ends_with('\\') || s == "." || s.ends_with("/.") || s.ends_with("\\.")
    }
}

/// Repeatedly strips trailing `/` and `/.` segments (preserving `"/"`) so symlink inspection
/// never triggers the POSIX `lstat("symlink/")` or `lstat("symlink/.")` dereference trap.
pub fn strip_trailing_slashes_and_dots(path: &Path) -> PathBuf {
    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let mut raw = path.as_os_str().as_bytes();
        loop {
            let prev_len = raw.len();
            while raw.len() > 1 && raw[raw.len() - 1] == b'/' {
                raw = &raw[..raw.len() - 1];
            }
            if raw.len() > 2 && raw.ends_with(b"/.") {
                raw = &raw[..raw.len() - 2];
            }
            if raw.len() == prev_len {
                break;
            }
        }
        PathBuf::from(OsStr::from_bytes(raw))
    }
    #[cfg(not(unix))]
    {
        path.to_path_buf()
    }
}

#[cfg(unix)]
pub(crate) mod unix_core {
    use std::ffi::{CString, OsStr};
    use std::fs;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::path::{Component, Path, PathBuf};

    pub(crate) fn to_cstring(seg: &OsStr) -> Result<CString, String> {
        CString::new(seg.as_bytes()).map_err(|_| "CONFINED_PATH_ESCAPE: interior NUL".to_string())
    }

    /// Clears `O_NONBLOCK` on an already-verified regular file fd so blocking `read_exact`/`write_all`
    /// never suffer spurious `EAGAIN` on FUSE/NFS/SMB or mandatory-locked mounts.
    pub(crate) fn clear_nonblock(fd: RawFd) -> Result<(), String> {
        // meow-trust-ignore: SEC-104 reason="Read fd status flags via POSIX fcntl(F_GETFL)" owner="@platform-sec"
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 {
            return Err(format!("CONFINED_FGETFL_FAILED: {}", io::Error::last_os_error()));
        }
        if (flags & libc::O_NONBLOCK) != 0 {
            // meow-trust-ignore: SEC-104 reason="Clear O_NONBLOCK after regular-file verification" owner="@platform-sec"
            if unsafe { libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK) } < 0 {
                return Err(format!("CONFINED_FSETFL_FAILED: {}", io::Error::last_os_error()));
            }
        }
        Ok(())
    }

    pub(crate) fn fsync_dirfd(fd: &OwnedFd, context: &str) -> Result<(), String> {
        // meow-trust-ignore: SEC-104 reason="Durable parent dirfd fsync with error check" owner="@platform-sec"
        let rc = unsafe { libc::fsync(fd.as_raw_fd()) };
        if rc != 0 {
            let err = io::Error::last_os_error();
            if !matches!(
                err.raw_os_error(),
                Some(libc::EINVAL) | Some(libc::ENOTSUP) | Some(libc::EROFS)
            ) {
                return Err(format!("CONFINED_DIR_FSYNC_FAILED: {context}: {err}"));
            }
        }
        Ok(())
    }

    fn normalize_os_root_prefixes(path: &Path) -> Result<PathBuf, String> {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| format!("CONFINED_CWD_FAILED: {e}"))?
                .join(path)
        };
        let mut clean = PathBuf::new();
        for c in abs.components() {
            match c {
                Component::RootDir => clean.push("/"),
                Component::Normal(seg) => {
                    if seg.as_bytes().contains(&0) {
                        return Err("CONFINED_PATH_ESCAPE: interior NUL".to_string());
                    }
                    clean.push(seg);
                }
                Component::CurDir => {}
                Component::ParentDir | Component::Prefix(_) => {
                    return Err(format!(
                        "CONFINED_PATH_ESCAPE: parent traversal rejected '{}'",
                        path.display()
                    ));
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            // On macOS, root-owned `/tmp -> private/tmp` and `/var -> private/var` are OS symlinks.
            // Rewriting only those two kernel root prefixes lets us walk every user component
            // strictly with O_NOFOLLOW without ever calling canonicalize().
            let raw = clean.as_os_str().as_bytes();
            if raw == b"/tmp" || raw.starts_with(b"/tmp/") {
                let mut rewritten = Vec::with_capacity(8 + raw.len());
                rewritten.extend_from_slice(b"/private");
                rewritten.extend_from_slice(raw);
                return Ok(PathBuf::from(OsStr::from_bytes(&rewritten)));
            }
            if raw == b"/var" || raw.starts_with(b"/var/") {
                let mut rewritten = Vec::with_capacity(8 + raw.len());
                rewritten.extend_from_slice(b"/private");
                rewritten.extend_from_slice(raw);
                return Ok(PathBuf::from(OsStr::from_bytes(&rewritten)));
            }
        }
        Ok(clean)
    }

    pub(crate) fn is_shared_os_dir(normalized: &Path) -> bool {
        let s = normalized.to_string_lossy();
        if matches!(
            s.as_ref(),
            "/" | "/tmp" | "/private" | "/private/tmp" | "/var" | "/private/var" | "/var/tmp"
                | "/private/var/tmp" | "/var/folders" | "/private/var/folders" | "/Users" | "/home"
        ) {
            return true;
        }
        if let Ok(td) = normalize_os_root_prefixes(&std::env::temp_dir()) {
            if normalized == td {
                return true;
            }
        }
        false
    }

    fn is_entry_symlink(parent: &OwnedFd, c_seg: &CString) -> bool {
        // meow-trust-ignore: SEC-104 reason="Zero-init POSIX stat struct before fstatat" owner="@platform-sec"
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // meow-trust-ignore: SEC-104 reason="Classify entry with AT_SYMLINK_NOFOLLOW" owner="@platform-sec"
        let rc = unsafe {
            libc::fstatat(
                parent.as_raw_fd(),
                c_seg.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        rc == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFLNK
    }

    pub(crate) fn step_dir_nofollow(
        parent: &OwnedFd,
        seg: &OsStr,
        create_missing: bool,
        is_anchor_leaf: bool,
    ) -> Result<OwnedFd, String> {
        let c_seg = to_cstring(seg)?;
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        // meow-trust-ignore: SEC-104 reason="Kernel POSIX openat(O_DIRECTORY|O_NOFOLLOW) step confinement" owner="@platform-sec"
        let mut fd = unsafe { libc::openat(parent.as_raw_fd(), c_seg.as_ptr(), flags) };
        if fd < 0 && create_missing {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::NotFound {
                // meow-trust-ignore: SEC-104 reason="Kernel POSIX mkdirat(0o700) confined subdir creation" owner="@platform-sec"
                let mk_rc = unsafe { libc::mkdirat(parent.as_raw_fd(), c_seg.as_ptr(), 0o700) };
                if mk_rc == 0 {
                    fsync_dirfd(parent, &seg.to_string_lossy())?;
                } else {
                    let mk_err = io::Error::last_os_error();
                    if mk_err.kind() != io::ErrorKind::AlreadyExists {
                        return Err(format!(
                            "CONFINED_MKDIR_FAILED: '{}': {mk_err}",
                            seg.to_string_lossy()
                        ));
                    }
                }
                // meow-trust-ignore: SEC-104 reason="Kernel POSIX openat(O_DIRECTORY|O_NOFOLLOW) post-mkdirat" owner="@platform-sec"
                fd = unsafe { libc::openat(parent.as_raw_fd(), c_seg.as_ptr(), flags) };
            }
        }
        if fd < 0 {
            let err = io::Error::last_os_error();
            let raw_err = err.raw_os_error();
            if raw_err == Some(libc::ELOOP)
                || (raw_err == Some(libc::ENOTDIR) && is_entry_symlink(parent, &c_seg))
            {
                let code = if is_anchor_leaf {
                    "CONFINED_ANCHOR_SYMLINK_REFUSED"
                } else {
                    "CONFINED_PARENT_SYMLINK_REFUSED"
                };
                return Err(format!("{code}: component '{}'", seg.to_string_lossy()));
            }
            if raw_err == Some(libc::ENOTDIR) {
                return Err(format!(
                    "CONFINED_NOT_A_DIRECTORY: '{}'",
                    seg.to_string_lossy()
                ));
            }
            if err.kind() == io::ErrorKind::NotFound {
                return Err(format!("CONFINED_NOT_FOUND: '{}'", seg.to_string_lossy()));
            }
            return Err(format!(
                "CONFINED_OPENAT_DIR_FAILED: '{}': {err}",
                seg.to_string_lossy()
            ));
        }
        // meow-trust-ignore: SEC-104 reason="Wrap validated non-negative POSIX dirfd in RAII OwnedFd" owner="@platform-sec"
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    /// Walks EVERY directory component from `/` down to `anchor_root` strictly via
    /// `openat(O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)` — zero `canonicalize()`, zero TOCTOU.
    pub(crate) fn open_anchor_dir(anchor_root: &Path, create_root: bool) -> Result<(OwnedFd, PathBuf), String> {
        let clean_anchor = super::strip_trailing_slashes_and_dots(anchor_root);
        let normalized = normalize_os_root_prefixes(&clean_anchor)?;
        let c_root = CString::new("/").expect("static root slash");
        // meow-trust-ignore: SEC-104 reason="Open filesystem root dirfd for O_NOFOLLOW step walk" owner="@platform-sec"
        let root_fd = unsafe {
            libc::open(
                c_root.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if root_fd < 0 {
            return Err(format!(
                "CONFINED_ROOT_OPEN_FAILED: {}",
                io::Error::last_os_error()
            ));
        }
        // meow-trust-ignore: SEC-104 reason="Wrap validated root dirfd in RAII OwnedFd" owner="@platform-sec"
        let mut cur = unsafe { OwnedFd::from_raw_fd(root_fd) };
        let segs: Vec<&OsStr> = normalized
            .components()
            .filter_map(|c| match c {
                Component::Normal(s) => Some(s),
                _ => None,
            })
            .collect();
        let total = segs.len();
        for (idx, seg) in segs.into_iter().enumerate() {
            let is_leaf = idx + 1 == total;
            match step_dir_nofollow(&cur, seg, create_root, is_leaf) {
                Ok(next) => cur = next,
                Err(e) if !create_root && e.starts_with("CONFINED_NOT_FOUND:") => {
                    return Err(format!(
                        "CONFINED_ANCHOR_MISSING: {}: {e}",
                        clean_anchor.display()
                    ));
                }
                Err(e) => return Err(e),
            }
        }
        Ok((cur, normalized))
    }

    pub(crate) fn ensure_dir_confined(dir: &Path) -> Result<(), String> {
        let (dir_fd, normalized) = open_anchor_dir(dir, true)?;
        if !is_shared_os_dir(&normalized) {
            // meow-trust-ignore: SEC-104 reason="FD-based fchmod(0o700) on validated private dirfd" owner="@platform-sec"
            let _ = unsafe { libc::fchmod(dir_fd.as_raw_fd(), 0o700) };
        }
        Ok(())
    }

    pub(crate) fn walk_parent_chain(
        anchor_root: &Path,
        clean_rel: &Path,
        create_missing: bool,
    ) -> Result<(OwnedFd, CString), String> {
        let mut components: Vec<&OsStr> = Vec::new();
        for c in clean_rel.components() {
            if let Component::Normal(s) = c {
                components.push(s);
            }
        }
        let leaf = components
            .pop()
            .ok_or_else(|| "CONFINED_PATH_ESCAPE: missing leaf filename".to_string())?;
        let (mut cur, _) = open_anchor_dir(anchor_root, create_missing)?;
        for dir_seg in components {
            cur = step_dir_nofollow(&cur, dir_seg, create_missing, false)?;
        }
        Ok((cur, to_cstring(leaf)?))
    }

    pub(crate) fn open_dir_rel_nofollow(anchor_root: &Path, dir_rel: &Path) -> Result<OwnedFd, String> {
        let (mut cur, _) = open_anchor_dir(anchor_root, false)?;
        if dir_rel.as_os_str().is_empty() || dir_rel == Path::new(".") {
            return Ok(cur);
        }
        let clean = super::normalize_confined_rel_path(dir_rel)?;
        for c in clean.components() {
            if let Component::Normal(seg) = c {
                cur = step_dir_nofollow(&cur, seg, false, false)?;
            }
        }
        Ok(cur)
    }

    /// Opens a regular file once strictly via kernel `openat(O_DIRECTORY|O_NOFOLLOW)` from `/`,
    /// rejecting trailing `/` or `/.`, symlinks (including dangling/ancestor), FIFOs, and directories,
    /// and clearing `O_NONBLOCK` after `is_file()` verification.
    pub(crate) fn open_regular_file_confined(
        path: &Path,
        write: bool,
        create: bool,
    ) -> Result<Option<fs::File>, String> {
        if super::path_has_trailing_slash_or_dot(path) {
            let clean = super::strip_trailing_slashes_and_dots(path);
            if let (Some(p), Some(l)) = (clean.parent(), clean.file_name()) {
                let p = if p.as_os_str().is_empty() { Path::new(".") } else { p };
                match open_anchor_dir(p, false) {
                    Ok((dfd, _)) => {
                        if let Ok(c_l) = to_cstring(l) {
                            if is_entry_symlink(&dfd, &c_l) {
                                return Err(format!("CONFINED_FILE_SYMLINK_REFUSED: {}", path.display()));
                            }
                        }
                    }
                    Err(e) if e.contains("SYMLINK_REFUSED") => return Err(e),
                    Err(_) => {}
                }
            }
            return Err(format!(
                "CONFINED_INVALID_FILE_TARGET: trailing slash or dot rejected '{}'",
                path.display()
            ));
        }
        let leaf = path
            .file_name()
            .ok_or_else(|| format!("CONFINED_INVALID_FILE_TARGET: {}", path.display()))?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let (dir_fd, _) = match open_anchor_dir(parent, create) {
            Ok(pair) => pair,
            Err(e) if !create && e.starts_with("CONFINED_ANCHOR_MISSING:") => return Ok(None),
            Err(e) => return Err(e),
        };
        let c_leaf = to_cstring(leaf)?;
        let mut flags = if write { libc::O_RDWR } else { libc::O_RDONLY };
        if create {
            flags |= libc::O_CREAT;
        }
        flags |= libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
        // meow-trust-ignore: SEC-104 reason="Kernel POSIX openat(O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC) regular file open" owner="@platform-sec"
        let fd = unsafe { libc::openat(dir_fd.as_raw_fd(), c_leaf.as_ptr(), flags, 0o600 as libc::c_uint) };
        if fd < 0 {
            let err = io::Error::last_os_error();
            if !create && err.kind() == io::ErrorKind::NotFound {
                return Ok(None);
            }
            if err.raw_os_error() == Some(libc::ELOOP) {
                return Err(format!("CONFINED_FILE_SYMLINK_REFUSED: {}", path.display()));
            }
            return Err(format!("CONFINED_FILE_OPEN_FAILED: {}: {err}", path.display()));
        }
        // meow-trust-ignore: SEC-104 reason="Wrap validated POSIX fd in std::fs::File" owner="@platform-sec"
        let file = unsafe { fs::File::from_raw_fd(fd) };
        let meta = file
            .metadata()
            .map_err(|e| format!("CONFINED_FSTAT_FAILED: {}: {e}", path.display()))?;
        if !meta.file_type().is_file() {
            return Err(format!("CONFINED_NOT_REGULAR_FILE: {}", path.display()));
        }
        clear_nonblock(file.as_raw_fd())?;
        if create {
            fsync_dirfd(&dir_fd, &path.display().to_string())?;
        }
        Ok(Some(file))
    }
}

/// Ensures `dir` exists strictly via kernel `openat(O_DIRECTORY|O_NOFOLLOW)` from `/` + `mkdirat(0o700)`
/// and fd-based `fchmod(0o700)` (never chmodding shared OS temp roots).
pub fn ensure_dir_confined_nofollow(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        unix_core::ensure_dir_confined(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir).map_err(|e| format!("CONFINED_MKDIR_FAILED: {}: {e}", dir.display()))
    }
}

/// Opens a regular file once via kernel `openat(O_DIRECTORY|O_NOFOLLOW)` from `/`, enforcing
/// regular-file verification, FIFO protection (`O_NONBLOCK` during open, cleared afterward), and
/// `Ok(None)` when absent with `create = false`.
pub fn open_regular_file_confined_nofollow(
    path: &Path,
    write: bool,
    create: bool,
) -> Result<Option<std::fs::File>, String> {
    #[cfg(unix)]
    {
        unix_core::open_regular_file_confined(path, write, create)
    }
    #[cfg(not(unix))]
    {
        if path_has_trailing_slash_or_dot(path) {
            return Err(format!("CONFINED_INVALID_FILE_TARGET: {}", path.display()));
        }
        if create {
            if let Some(p) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
        }
        match fs::OpenOptions::new().read(true).write(write).create(create).truncate(false).open(path) {
            Ok(f) => {
                if !f.metadata().map_err(|e| e.to_string())?.file_type().is_file() {
                    return Err(format!("CONFINED_NOT_REGULAR_FILE: {}", path.display()));
                }
                Ok(Some(f))
            }
            Err(e) if !create && e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}
