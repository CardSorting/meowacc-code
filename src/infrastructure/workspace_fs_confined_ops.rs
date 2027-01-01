// [LAYER: INFRASTRUCTURE]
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
use crate::infrastructure::workspace_cas_tx::cas_telemetry;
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
use crate::infrastructure::workspace_fs_confined::posix_at;
use crate::infrastructure::workspace_fs_confined::{ConfinedLeafState, ConfinedWorkspaceDir};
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
use std::ffi::CString;
use std::fs;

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
    pub fn inspect_leaf(&self, rel: &str) -> Result<ConfinedLeafState, String> {
        use std::os::unix::fs::MetadataExt;
        use std::os::unix::io::{AsRawFd, FromRawFd};

        let comps = Self::parse_rel_components(rel)?;
        let (parents, leaf) = comps.split_at(comps.len() - 1);
        let parent_file = match self.open_dir_chain(parents, false, None) {
            Ok(f) => f,
            Err(e) if e.starts_with("CAS_CONFINEMENT_ENOENT:") => {
                return Ok(ConfinedLeafState::Absent)
            }
            Err(e) => return Err(e),
        };
        let parent_fd = parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let c_leaf = CString::new(leaf[0].as_bytes()).map_err(|_| "NUL in leaf".to_string())?;
        let flags =
            posix_at::O_RDONLY | posix_at::O_NOFOLLOW | posix_at::O_NONBLOCK | posix_at::O_CLOEXEC;
        let fd = unsafe { posix_at::openat(parent_fd, c_leaf.as_ptr(), flags) };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::NotFound {
                return Ok(ConfinedLeafState::Absent);
            }
            if err.raw_os_error() == Some(posix_at::ELOOP_ERRNO) {
                return Ok(ConfinedLeafState::Symlink);
            }
            return Err(format!("CAS_CONFINEMENT_INSPECT_FAILED: '{rel}': {err}"));
        }
        let file = unsafe { fs::File::from_raw_fd(fd) };
        let meta = file
            .metadata()
            .map_err(|e| format!("CAS_CONFINEMENT_STAT_FAILED: '{rel}': {e}"))?;
        if meta.dev() != self.root_id.dev {
            return Err(format!(
                "CAS_MOUNT_BOUNDARY_CROSSED: '{rel}' crossed filesystem boundary"
            ));
        }
        if meta.is_file() {
            Ok(ConfinedLeafState::RegularFile(file, meta))
        } else if meta.is_dir() {
            Ok(ConfinedLeafState::Directory)
        } else {
            Ok(ConfinedLeafState::Other)
        }
    }

    pub fn create_file_excl(&self, rel: &str, mode: u32) -> Result<fs::File, String> {
        use std::os::unix::io::{AsRawFd, FromRawFd};

        let comps = Self::parse_rel_components(rel)?;
        let (parents, leaf) = comps.split_at(comps.len() - 1);
        let parent_file = self.open_dir_chain(parents, false, None)?;
        let parent_fd = parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let c_leaf = CString::new(leaf[0].as_bytes()).map_err(|_| "NUL in leaf".to_string())?;
        let flags = posix_at::O_WRONLY
            | posix_at::O_CREAT
            | posix_at::O_EXCL
            | posix_at::O_NOFOLLOW
            | posix_at::O_CLOEXEC;
        let fd = unsafe {
            posix_at::openat(
                parent_fd,
                c_leaf.as_ptr(),
                flags,
                mode as std::os::raw::c_uint,
            )
        };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!("CAS_CONFINEMENT_CREATE_FAILED: '{rel}': {err}"));
        }
        Ok(unsafe { fs::File::from_raw_fd(fd) })
    }

    pub fn rename_confined(
        &self,
        src_rel: &str,
        dst_rel: &str,
        create_dst_parents: bool,
        created_dirs: Option<&mut Vec<String>>,
    ) -> Result<(), String> {
        use std::os::unix::io::AsRawFd;

        let src_comps = Self::parse_rel_components(src_rel)?;
        let dst_comps = Self::parse_rel_components(dst_rel)?;
        let (src_parents, src_leaf) = src_comps.split_at(src_comps.len() - 1);
        let (dst_parents, dst_leaf) = dst_comps.split_at(dst_comps.len() - 1);

        let src_parent_file = self.open_dir_chain(src_parents, false, None)?;
        let dst_parent_file = self.open_dir_chain(dst_parents, create_dst_parents, created_dirs)?;
        let src_fd = src_parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let dst_fd = dst_parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let c_src = CString::new(src_leaf[0].as_bytes()).map_err(|_| "NUL in src".to_string())?;
        let c_dst = CString::new(dst_leaf[0].as_bytes()).map_err(|_| "NUL in dst".to_string())?;

        if unsafe { posix_at::renameat(src_fd, c_src.as_ptr(), dst_fd, c_dst.as_ptr()) } != 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!(
                "CAS_CONFINEMENT_RENAME_FAILED: '{src_rel}' -> '{dst_rel}': {err}"
            ));
        }
        Ok(())
    }

    /// Creates a descriptor-confined hard link (`linkat(..., 0)` — never follows symlinks)
    /// so overwritten destinations keep their old inode pinned for rollback with zero ENOENT gap.
    pub fn hardlink_confined(&self, src_rel: &str, dst_rel: &str) -> Result<(), String> {
        use std::os::unix::io::AsRawFd;

        let src_comps = Self::parse_rel_components(src_rel)?;
        let dst_comps = Self::parse_rel_components(dst_rel)?;
        let (src_parents, src_leaf) = src_comps.split_at(src_comps.len() - 1);
        let (dst_parents, dst_leaf) = dst_comps.split_at(dst_comps.len() - 1);

        let src_parent_file = self.open_dir_chain(src_parents, false, None)?;
        let dst_parent_file = self.open_dir_chain(dst_parents, false, None)?;
        let src_fd = src_parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let dst_fd = dst_parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let c_src = CString::new(src_leaf[0].as_bytes()).map_err(|_| "NUL in src".to_string())?;
        let c_dst = CString::new(dst_leaf[0].as_bytes()).map_err(|_| "NUL in dst".to_string())?;

        if unsafe { posix_at::linkat(src_fd, c_src.as_ptr(), dst_fd, c_dst.as_ptr(), 0) } != 0 {
            let err = std::io::Error::last_os_error();
            return Err(format!(
                "CAS_CONFINEMENT_LINK_FAILED: '{src_rel}' -> '{dst_rel}': {err}"
            ));
        }
        Ok(())
    }

    pub fn unlink_file_confined(&self, rel: &str) -> Result<bool, String> {
        use std::os::unix::io::AsRawFd;

        let comps = Self::parse_rel_components(rel)?;
        let (parents, leaf) = comps.split_at(comps.len() - 1);
        let parent_file = match self.open_dir_chain(parents, false, None) {
            Ok(f) => f,
            Err(e) if e.starts_with("CAS_CONFINEMENT_ENOENT:") => return Ok(false),
            Err(e) => return Err(e),
        };
        let parent_fd = parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let c_leaf = CString::new(leaf[0].as_bytes()).map_err(|_| "NUL in leaf".to_string())?;
        if unsafe { posix_at::unlinkat(parent_fd, c_leaf.as_ptr(), 0) } != 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::NotFound {
                return Ok(false);
            }
            return Err(format!("CAS_CONFINEMENT_UNLINK_FAILED: '{rel}': {err}"));
        }
        Ok(true)
    }

    pub fn rmdir_confined(&self, rel: &str) -> Result<bool, String> {
        use std::os::unix::io::AsRawFd;

        let comps = Self::parse_rel_components(rel)?;
        let (parents, leaf) = comps.split_at(comps.len() - 1);
        let parent_file = match self.open_dir_chain(parents, false, None) {
            Ok(f) => f,
            Err(e) if e.starts_with("CAS_CONFINEMENT_ENOENT:") => return Ok(false),
            Err(e) => return Err(e),
        };
        let parent_fd = parent_file
            .as_ref()
            .map_or_else(|| self.root_file.as_raw_fd(), |f| f.as_raw_fd());
        let c_leaf = CString::new(leaf[0].as_bytes()).map_err(|_| "NUL in leaf".to_string())?;
        if unsafe { posix_at::unlinkat(parent_fd, c_leaf.as_ptr(), posix_at::AT_REMOVEDIR) } != 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::NotFound {
                return Ok(false);
            }
            let raw = err.raw_os_error().unwrap_or(0);
            if raw == posix_at::ENOTEMPTY_ERRNO || raw == posix_at::EEXIST_ERRNO {
                return Err(format!("CAS_CONFINEMENT_NOTEMPTY: '{rel}': {err}"));
            }
            if raw == posix_at::ENOTDIR_ERRNO {
                return Err(format!("CAS_CONFINEMENT_NOTDIR: '{rel}': {err}"));
            }
            return Err(format!("CAS_CONFINEMENT_RMDIR_FAILED: '{rel}': {err}"));
        }
        Ok(true)
    }

    pub fn sync_rel_dir(&self, rel_dir: &str) -> Result<(), String> {
        if rel_dir.is_empty() {
            self.root_file
                .sync_all()
                .map_err(|e| format!("CAS_CONFINEMENT_SYNCDIR_FAILED: root: {e}"))?;
            cas_telemetry::record_dir_sync();
            return Ok(());
        }
        let comps = Self::parse_rel_components(rel_dir)?;
        if let Some(dir_file) = self.open_dir_chain(&comps, false, None)? {
            dir_file
                .sync_all()
                .map_err(|e| format!("CAS_CONFINEMENT_SYNCDIR_FAILED: '{rel_dir}': {e}"))?;
            cas_telemetry::record_dir_sync();
        }
        Ok(())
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
    pub fn inspect_leaf(&self, _rel: &str) -> Result<ConfinedLeafState, String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
    pub fn create_file_excl(&self, _rel: &str, _mode: u32) -> Result<fs::File, String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
    pub fn rename_confined(
        &self,
        _s: &str,
        _d: &str,
        _c: bool,
        _l: Option<&mut Vec<String>>,
    ) -> Result<(), String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
    pub fn hardlink_confined(&self, _s: &str, _d: &str) -> Result<(), String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
    pub fn unlink_file_confined(&self, _rel: &str) -> Result<bool, String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
    pub fn rmdir_confined(&self, _rel: &str) -> Result<bool, String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
    pub fn sync_rel_dir(&self, _rel_dir: &str) -> Result<(), String> {
        Err("CAS_CONFINEMENT_UNSUPPORTED".to_string())
    }
}
