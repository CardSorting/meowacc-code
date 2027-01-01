// [LAYER: INFRASTRUCTURE]
//! Kernel-enforced step-by-step POSIX `openat` / `O_DIRECTORY` / `O_NOFOLLOW` filesystem
//! confinement for external state roots, DR snapshots, OAuth stores, and WAL storage.
//!
//! Delegates root-to-anchor stepping and regular-file single-fd opening to `confined_fs_core`,
//! and provides bounded `read_file_confined_nofollow`, atomic `write_atomic_confined_nofollow`
//! (`O_CREAT|O_EXCL|O_NOFOLLOW`, `0o600`, `renameat`, checked `fsync(dirfd)`), `unlink_file_confined_nofollow`
//! (strict `S_IFREG` only), and `fdopendir` + `fstatat(AT_SYMLINK_NOFOLLOW)` listing/walking.

pub use crate::infrastructure::confined_fs_core::{ensure_dir_confined_nofollow, normalize_confined_rel_path, open_regular_file_confined_nofollow, path_has_trailing_slash_or_dot, strip_trailing_slashes_and_dots};
#[cfg(not(unix))]
use std::fs;
#[cfg(not(unix))]
use std::io::{Read, Write};
use std::path::Path;
#[cfg(not(unix))]
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
mod unix_openat {
    use crate::infrastructure::confined_fs_core::unix_core::{clear_nonblock, fsync_dirfd, open_anchor_dir, open_dir_rel_nofollow, step_dir_nofollow, walk_parent_chain};
    use std::ffi::{CStr, CString, OsStr};
    use std::fs;
    use std::io::{self, Read, Write};
    use std::os::unix::io::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct DirGuard(*mut libc::DIR);
    impl Drop for DirGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // meow-trust-ignore: SEC-104 reason="RAII closedir on validated fdopendir handle" owner="@platform-sec"
                unsafe { libc::closedir(self.0) };
            }
        }
    }

    pub fn read_file_confined(
        anchor_root: &Path,
        rel_path: &Path,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        let clean = crate::infrastructure::confined_fs_core::normalize_confined_rel_path(rel_path)?;
        let (dir_fd, c_leaf) = match walk_parent_chain(anchor_root, &clean, false) {
            Ok(pair) => pair,
            Err(e) if e.starts_with("CONFINED_NOT_FOUND:") || e.starts_with("CONFINED_ANCHOR_MISSING:") => {
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        // meow-trust-ignore: SEC-104 reason="Kernel POSIX openat(O_RDONLY|O_NOFOLLOW|O_CLOEXEC|O_NONBLOCK) leaf read" owner="@platform-sec"
        let fd = unsafe {
            libc::openat(
                dir_fd.as_raw_fd(),
                c_leaf.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::NotFound {
                return Ok(None);
            }
            if err.raw_os_error() == Some(libc::ELOOP) {
                return Err(format!("CONFINED_FILE_SYMLINK_REFUSED: {}", clean.display()));
            }
            return Err(format!("CONFINED_READ_OPEN_FAILED: {}: {err}", clean.display()));
        }
        // meow-trust-ignore: SEC-104 reason="Transfer validated POSIX file fd to std::fs::File" owner="@platform-sec"
        let file = unsafe { fs::File::from_raw_fd(fd) };
        let meta = file
            .metadata()
            .map_err(|e| format!("CONFINED_FSTAT_FAILED: {}: {e}", clean.display()))?;
        if !meta.file_type().is_file() {
            return Err(format!("CONFINED_NOT_REGULAR_FILE: {}", clean.display()));
        }
        clear_nonblock(file.as_raw_fd())?;
        if meta.len() > max_bytes as u64 {
            return Err(format!(
                "CONFINED_FILE_TOO_LARGE: {} ({} > {max_bytes} bytes)",
                clean.display(),
                meta.len()
            ));
        }
        let mut buf = Vec::with_capacity((meta.len() as usize).min(64 * 1024));
        file.take(max_bytes as u64 + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("CONFINED_READ_FAILED: {}: {e}", clean.display()))?;
        if buf.len() > max_bytes {
            return Err(format!(
                "CONFINED_FILE_TOO_LARGE: {} exceeded {max_bytes} bytes",
                clean.display()
            ));
        }
        Ok(Some(buf))
    }

    pub fn write_atomic_confined(
        anchor_root: &Path,
        rel_path: &Path,
        bytes: &[u8],
    ) -> Result<(), String> {
        let clean = crate::infrastructure::confined_fs_core::normalize_confined_rel_path(rel_path)?;
        let (dir_fd, c_leaf) = walk_parent_chain(anchor_root, &clean, true)?;

        // meow-trust-ignore: SEC-104 reason="Zero-init POSIX stat struct before fstatat" owner="@platform-sec"
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // meow-trust-ignore: SEC-104 reason="Kernel POSIX fstatat(AT_SYMLINK_NOFOLLOW) symlink guard" owner="@platform-sec"
        let st_rc = unsafe {
            libc::fstatat(
                dir_fd.as_raw_fd(),
                c_leaf.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if st_rc == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFLNK {
            return Err(format!("RUNTIME_FILE_SYMLINK_REFUSED: {}", clean.display()));
        }

        static TMP_SEQ: AtomicU64 = AtomicU64::new(1);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let leaf_str = c_leaf.to_string_lossy();
        let tmp_name = format!(".{leaf_str}.tmp.{}.{seq}", std::process::id());
        let c_tmp = CString::new(tmp_name.as_bytes())
            .map_err(|_| "CONFINED_PATH_ESCAPE: tmp NUL".to_string())?;

        // meow-trust-ignore: SEC-104 reason="Kernel POSIX openat(O_CREAT|O_EXCL|O_NOFOLLOW, 0o600) atomic temp" owner="@platform-sec"
        let tmp_fd = unsafe {
            libc::openat(
                dir_fd.as_raw_fd(),
                c_tmp.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600 as libc::c_uint,
            )
        };
        if tmp_fd < 0 {
            let err = io::Error::last_os_error();
            return Err(format!("CONFINED_TMP_CREATE_FAILED: {}: {err}", clean.display()));
        }
        // meow-trust-ignore: SEC-104 reason="Transfer validated O_EXCL temp fd to std::fs::File" owner="@platform-sec"
        let mut tmp_file = unsafe { fs::File::from_raw_fd(tmp_fd) };
        let write_ok = tmp_file.write_all(bytes).and_then(|()| tmp_file.sync_all());
        drop(tmp_file);
        if let Err(err) = write_ok {
            // meow-trust-ignore: SEC-104 reason="Cleanup failed confined atomic temp file via unlinkat" owner="@platform-sec"
            unsafe { libc::unlinkat(dir_fd.as_raw_fd(), c_tmp.as_ptr(), 0) };
            return Err(format!("CONFINED_TMP_WRITE_FAILED: {}: {err}", clean.display()));
        }

        // meow-trust-ignore: SEC-104 reason="Kernel POSIX renameat within same confined dirfd" owner="@platform-sec"
        let ren_rc = unsafe {
            libc::renameat(
                dir_fd.as_raw_fd(),
                c_tmp.as_ptr(),
                dir_fd.as_raw_fd(),
                c_leaf.as_ptr(),
            )
        };
        if ren_rc != 0 {
            let err = io::Error::last_os_error();
            // meow-trust-ignore: SEC-104 reason="Cleanup confined temp file after renameat error" owner="@platform-sec"
            unsafe { libc::unlinkat(dir_fd.as_raw_fd(), c_tmp.as_ptr(), 0) };
            return Err(format!("CONFINED_RENAMEAT_FAILED: {}: {err}", clean.display()));
        }
        fsync_dirfd(&dir_fd, &clean.display().to_string())?;
        Ok(())
    }

    pub fn unlink_file_confined(anchor_root: &Path, rel_path: &Path) -> Result<bool, String> {
        let clean = crate::infrastructure::confined_fs_core::normalize_confined_rel_path(rel_path)?;
        let (dir_fd, c_leaf) = match walk_parent_chain(anchor_root, &clean, false) {
            Ok(pair) => pair,
            Err(e) if e.starts_with("CONFINED_NOT_FOUND:") || e.starts_with("CONFINED_ANCHOR_MISSING:") => {
                return Ok(false);
            }
            Err(e) => return Err(e),
        };
        // meow-trust-ignore: SEC-104 reason="Zero-init POSIX stat struct before fstatat" owner="@platform-sec"
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // meow-trust-ignore: SEC-104 reason="Kernel POSIX fstatat(AT_SYMLINK_NOFOLLOW) before unlinkat" owner="@platform-sec"
        let st_rc = unsafe {
            libc::fstatat(
                dir_fd.as_raw_fd(),
                c_leaf.as_ptr(),
                &mut st,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if st_rc != 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::NotFound {
                return Ok(false);
            }
            return Err(format!("CONFINED_FSTAT_FAILED: {}: {err}", clean.display()));
        }
        let kind = st.st_mode & libc::S_IFMT;
        if kind == libc::S_IFLNK {
            return Err(format!("CONFINED_FILE_SYMLINK_REFUSED: {}", clean.display()));
        }
        if kind != libc::S_IFREG {
            return Err(format!("CONFINED_NOT_REGULAR_FILE: {}", clean.display()));
        }
        // meow-trust-ignore: SEC-104 reason="Kernel POSIX unlinkat on confined regular file" owner="@platform-sec"
        let rc = unsafe { libc::unlinkat(dir_fd.as_raw_fd(), c_leaf.as_ptr(), 0) };
        if rc != 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::NotFound {
                return Ok(false);
            }
            return Err(format!("CONFINED_UNLINK_FAILED: {}: {err}", clean.display()));
        }
        fsync_dirfd(&dir_fd, &clean.display().to_string())?;
        Ok(true)
    }

    fn read_dir_entries_fd(dir_fd: OwnedFd) -> Result<Vec<(String, bool, u64)>, String> {
        let raw_fd = dir_fd.into_raw_fd();
        // meow-trust-ignore: SEC-104 reason="Kernel POSIX fdopendir over validated O_NOFOLLOW dirfd" owner="@platform-sec"
        let dp = unsafe { libc::fdopendir(raw_fd) };
        if dp.is_null() {
            let err = io::Error::last_os_error();
            // meow-trust-ignore: SEC-104 reason="Close raw_fd when fdopendir fails" owner="@platform-sec"
            unsafe { libc::close(raw_fd) };
            return Err(format!("CONFINED_FDOPENDIR_FAILED: {err}"));
        }
        let guard = DirGuard(dp);
        // meow-trust-ignore: SEC-104 reason="Fetch dirfd from live DIR handle for fstatat" owner="@platform-sec"
        let dfd = unsafe { libc::dirfd(guard.0) };
        let mut entries = Vec::new();
        loop {
            // meow-trust-ignore: SEC-104 reason="Read next POSIX dirent entry from confined DIR handle" owner="@platform-sec"
            let ent = unsafe { libc::readdir(guard.0) };
            if ent.is_null() {
                break;
            }
            // meow-trust-ignore: SEC-104 reason="Read NUL-terminated d_name CStr from valid dirent" owner="@platform-sec"
            let c_name = unsafe { CStr::from_ptr((*ent).d_name.as_ptr()) };
            let name_bytes = c_name.to_bytes();
            if name_bytes == b"." || name_bytes == b".." {
                continue;
            }
            let Ok(name_str) = std::str::from_utf8(name_bytes) else {
                continue;
            };
            // meow-trust-ignore: SEC-104 reason="Zero-init POSIX stat struct before fstatat" owner="@platform-sec"
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            // meow-trust-ignore: SEC-104 reason="Classify directory entry without following symlinks" owner="@platform-sec"
            if unsafe { libc::fstatat(dfd, c_name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
                continue;
            }
            let kind = st.st_mode & libc::S_IFMT;
            if kind == libc::S_IFREG {
                entries.push((name_str.to_string(), false, st.st_size.max(0) as u64));
            } else if kind == libc::S_IFDIR {
                entries.push((name_str.to_string(), true, 0));
            }
        }
        drop(guard);
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(entries)
    }

    pub fn list_dir_regular_files_confined(
        anchor_root: &Path,
        dir_rel: &Path,
    ) -> Result<Vec<String>, String> {
        let dir_fd = match open_dir_rel_nofollow(anchor_root, dir_rel) {
            Ok(fd) => fd,
            Err(e) if e.starts_with("CONFINED_NOT_FOUND:") || e.starts_with("CONFINED_ANCHOR_MISSING:") => {
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        };
        let entries = read_dir_entries_fd(dir_fd)?;
        Ok(entries
            .into_iter()
            .filter(|(_, is_dir, _)| !*is_dir)
            .map(|(name, _, _)| name)
            .collect())
    }

    fn walk_fd_recursive(
        dir_fd: OwnedFd,
        rel_prefix: &str,
        skip_dir_name: Option<&str>,
        depth: usize,
        max_depth: usize,
        max_files: usize,
        out: &mut Vec<(String, u64)>,
    ) -> Result<(), String> {
        if depth > max_depth {
            return Err("max_directory_depth_exceeded".to_string());
        }
        // meow-trust-ignore: SEC-104 reason="dup(O_CLOEXEC) dirfd for safe openat recursion after fdopendir" owner="@platform-sec"
        let dup_raw = unsafe { libc::fcntl(dir_fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
        if dup_raw < 0 {
            return Err(format!("CONFINED_DUPFD_FAILED: {}", io::Error::last_os_error()));
        }
        // meow-trust-ignore: SEC-104 reason="Wrap validated dup'd dirfd in OwnedFd" owner="@platform-sec"
        let dup_fd = unsafe { OwnedFd::from_raw_fd(dup_raw) };
        let entries = read_dir_entries_fd(dir_fd)?;
        for (name, is_dir, size) in entries {
            let rel = if rel_prefix.is_empty() {
                name.clone()
            } else {
                format!("{rel_prefix}/{name}")
            };
            if is_dir {
                if skip_dir_name == Some(name.as_str()) {
                    continue;
                }
                if let Ok(child_fd) = step_dir_nofollow(&dup_fd, OsStr::new(&name), false, false) {
                    walk_fd_recursive(child_fd, &rel, skip_dir_name, depth + 1, max_depth, max_files, out)?;
                }
            } else {
                if out.len() >= max_files {
                    return Err("max_walk_files_exceeded".to_string());
                }
                out.push((rel, size));
            }
        }
        Ok(())
    }

    pub fn walk_regular_files_confined(
        anchor_root: &Path,
        skip_dir_name: Option<&str>,
        max_depth: usize,
        max_files: usize,
    ) -> Result<Vec<(String, u64)>, String> {
        let (root_fd, _) = match open_anchor_dir(anchor_root, false) {
            Ok(pair) => pair,
            Err(e) if e.starts_with("CONFINED_ANCHOR_MISSING:") => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut out = Vec::new();
        walk_fd_recursive(root_fd, "", skip_dir_name, 0, max_depth, max_files, &mut out)?;
        Ok(out)
    }
}

/// Reads `rel_path` strictly inside `anchor_root` using step-by-step `openat(O_DIRECTORY|O_NOFOLLOW)`
/// from `/` with `O_NONBLOCK` (cleared after `is_file()` verification).
pub fn read_file_confined_nofollow(
    anchor_root: &Path,
    rel_path: &Path,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, String> {
    #[cfg(unix)]
    {
        unix_openat::read_file_confined(anchor_root, rel_path, max_bytes)
    }
    #[cfg(not(unix))]
    {
        let clean = normalize_confined_rel_path(rel_path)?;
        let full = anchor_root.join(&clean);
        match fs::File::open(&full) {
            Ok(f) => {
                let mut buf = Vec::new();
                f.take(max_bytes as u64 + 1)
                    .read_to_end(&mut buf)
                    .map_err(|e| e.to_string())?;
                if buf.len() > max_bytes {
                    return Err(format!("CONFINED_FILE_TOO_LARGE: {}", clean.display()));
                }
                Ok(Some(buf))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Atomically writes `bytes` to `rel_path` inside `anchor_root` (`0o600`, `O_CREAT|O_EXCL|O_NOFOLLOW`,
/// `renameat`, checked parent `fsync`) while refusing symlinked ancestors, intermediate dirs, or leaves.
pub fn write_atomic_confined_nofollow(
    anchor_root: &Path,
    rel_path: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    #[cfg(unix)]
    {
        unix_openat::write_atomic_confined(anchor_root, rel_path, bytes)
    }
    #[cfg(not(unix))]
    {
        let clean = normalize_confined_rel_path(rel_path)?;
        let dest = anchor_root.join(&clean);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let tmp = dest.with_extension(format!(
            "tmp.{}.{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        f.write_all(bytes)
            .and_then(|()| f.sync_all())
            .map_err(|e| e.to_string())?;
        drop(f);
        fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Unlinks a regular file (`S_IFREG` only) at `rel_path` strictly inside `anchor_root` via
/// `openat(O_DIRECTORY|O_NOFOLLOW)` + `fstatat(AT_SYMLINK_NOFOLLOW)` + `unlinkat` + parent `fsync`.
pub fn unlink_file_confined_nofollow(anchor_root: &Path, rel_path: &Path) -> Result<bool, String> {
    #[cfg(unix)]
    {
        unix_openat::unlink_file_confined(anchor_root, rel_path)
    }
    #[cfg(not(unix))]
    {
        let clean = normalize_confined_rel_path(rel_path)?;
        let full = anchor_root.join(&clean);
        match fs::remove_file(&full) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Lists sorted regular-file names inside `dir_rel` under `anchor_root` strictly via
/// `openat(O_DIRECTORY|O_NOFOLLOW)` + `fdopendir`/`fstatat(AT_SYMLINK_NOFOLLOW)`.
pub fn list_dir_confined_nofollow(
    anchor_root: &Path,
    dir_rel: &Path,
) -> Result<Vec<String>, String> {
    #[cfg(unix)]
    {
        unix_openat::list_dir_regular_files_confined(anchor_root, dir_rel)
    }
    #[cfg(not(unix))]
    {
        let dir = if dir_rel.as_os_str().is_empty() || dir_rel == Path::new(".") {
            anchor_root.to_path_buf()
        } else {
            anchor_root.join(normalize_confined_rel_path(dir_rel)?)
        };
        let Ok(rd) = fs::read_dir(&dir) else { return Ok(Vec::new()); };
        let mut names = Vec::new();
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                if let Some(n) = e.file_name().to_str() {
                    names.push(n.to_string());
                }
            }
        }
        names.sort();
        Ok(names)
    }
}

/// Recursively walks regular files under `anchor_root` via `openat(O_DIRECTORY|O_NOFOLLOW)` + `fdopendir`.
pub fn walk_regular_files_confined_nofollow(
    anchor_root: &Path,
    skip_dir_name: Option<&str>,
    max_depth: usize,
    max_files: usize,
) -> Result<Vec<(String, u64)>, String> {
    #[cfg(unix)]
    {
        unix_openat::walk_regular_files_confined(anchor_root, skip_dir_name, max_depth, max_files)
    }
    #[cfg(not(unix))]
    {
        fn walk(
            dir: &Path,
            root: &Path,
            skip_dir: Option<&str>,
            depth: usize,
            max_depth: usize,
            max_files: usize,
            out: &mut Vec<(String, u64)>,
        ) -> Result<(), String> {
            if depth > max_depth { return Err("max_directory_depth_exceeded".to_string()); }
            let Ok(rd) = fs::read_dir(dir) else { return Ok(()); };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_symlink() { continue; }
                if ft.is_dir() {
                    if skip_dir == e.file_name().to_str() { continue; }
                    walk(&p, root, skip_dir, depth + 1, max_depth, max_files, out)?;
                } else if ft.is_file() {
                    if out.len() >= max_files { return Err("max_walk_files_exceeded".to_string()); }
                    let sz = e.metadata().map(|m| m.len()).unwrap_or(0);
                    if let Ok(rel) = p.strip_prefix(root) {
                        out.push((rel.to_string_lossy().replace('\\', "/"), sz));
                    }
                }
            }
            Ok(())
        }
        let mut out = Vec::new();
        walk(anchor_root, anchor_root, skip_dir_name, 0, max_depth, max_files, &mut out)?;
        Ok(out)
    }
}
