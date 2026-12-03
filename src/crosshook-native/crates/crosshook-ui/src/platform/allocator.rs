//! glibc `malloc` tuning for the native UI process (YAN-2795).
//!
//! glibc raises its mmap threshold every time an mmapped chunk is freed (up
//! to 32 MB on 64-bit). After the first cover decodes, the decode buffers and
//! textures (a few hundred KiB to a few MiB each) are then carved out of the
//! heap and the per-thread arenas of the decode workers instead. Freed, they
//! stay in those arenas as fragmented free space that `free` never returns to
//! the kernel, so the idle PSS keeps it. On E1 that was about 30 MB at idle
//! after start and about 70 MB more after a Library scroll.
//!
//! Fixing the threshold turns the dynamic adjustment off: every allocation of
//! at least [`MMAP_THRESHOLD`] gets its own mapping, which `free` unmaps at
//! once. Small allocations are unchanged. Large allocations are rare (decodes
//! and texture uploads, never on the idle path), so the extra `mmap`/`munmap`
//! calls cost nothing measurable.
//!
//! Storage boundary: runtime-only process configuration; nothing persisted.

/// Allocations of at least this many bytes are mmapped and returned to the
/// kernel when freed. glibc's own starting value, kept fixed.
pub const MMAP_THRESHOLD: usize = 128 * 1024;

/// Applies the tuning. Call it first in `main`, before threads start and
/// before large allocations exist. Returns whether glibc accepted it; on
/// other C libraries it does nothing and returns `false`.
pub fn tune() -> bool {
    imp::tune()
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod imp {
    pub(super) fn tune() -> bool {
        let threshold = libc::c_int::try_from(super::MMAP_THRESHOLD).unwrap_or(libc::c_int::MAX);
        // SAFETY: `mallopt` only changes allocator parameters; it is safe to
        // call at any time and with any value (invalid values return 0).
        unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, threshold) == 1 }
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
mod imp {
    pub(super) fn tune() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    fn glibc_accepts_the_fixed_threshold() {
        assert!(tune());
        // Idempotent: the shell may relaunch itself on a CPU renderer.
        assert!(tune());
    }
}
