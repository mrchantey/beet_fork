//! How this crate forks.
use nix::errno::Errno;
use nix::unistd::{self, ForkResult};
use procfs::process::{Process, VmFlags};
use procfs::{Current, Meminfo};
use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

/// Forks this process, whatever it has mapped.
///
/// By default Linux refuses a fork, `ENOMEM`, where a single writable private
/// mapping is larger than the machine's memory and swap, touched or not. It
/// merges mappings side by side into one, so a process whose mappings were
/// each allowed, ie the stacks of its threads, may have such a one. A fork
/// refused is tried again with each of those held apart as smaller ones, which
/// the kernel weighs one at a time.
///
/// # Safety
///
/// As [`nix::unistd::fork`]'s.
pub(crate) unsafe fn fork() -> nix::Result<ForkResult> {
    // Held over every fork, so none has its mappings put back by another's, and
    // a child is never forked with it held by a thread it does not have.
    static FORKING: Mutex<()> = Mutex::new(());
    let _forking = FORKING.lock().unwrap_or_else(PoisonError::into_inner);

    match unsafe { unistd::fork() } {
        Err(Errno::ENOMEM) => {
            let apart = HeldApart::new();
            let forked = unsafe { unistd::fork() };
            if matches!(forked, Ok(ForkResult::Child)) {
                // Left apart for the forks of its own.
                std::mem::forget(apart);
            }
            forked
        }
        forked => forked,
    }
}

/// Mappings too large to fork, each held apart as smaller ones until dropped.
///
/// Every other part of one has whether a core dump holds it turned around,
/// since the kernel never merges mappings that differ in that.
struct HeldApart {
    parts: Vec<Part>,
}

/// A part of a mapping told apart from those beside it.
struct Part {
    address: u64,
    len: u64,
    is_dumped: bool,
}

impl HeldApart {
    fn new() -> Self {
        // Without a `/proc` to read the fork stays refused, and says so.
        Self {
            parts: Self::find().unwrap_or_default(),
        }
    }

    /// Holds every mapping past the machine's memory apart.
    fn find() -> procfs::ProcResult<Vec<Part>> {
        let meminfo = Meminfo::current()?;
        let most = meminfo.mem_total + meminfo.swap_total;
        // Half of what is allowed, in whole pages of any size.
        let len = (most / 2).next_multiple_of(1 << 21);
        let mut parts = vec![];
        for map in Process::myself()?.smaps()? {
            let (start, end) = map.address;
            let flags = map.extension.vm_flags;
            if end - start <= most || !flags.contains(VmFlags::AC) {
                continue;
            }
            let is_dumped = !flags.contains(VmFlags::DD);
            for address in (start..end).step_by(2 * len as usize) {
                let part = Part {
                    address,
                    len: len.min(end - address),
                    is_dumped,
                };
                part.set_dumped(!is_dumped);
                parts.push(part);
            }
        }
        Ok(parts)
    }
}

impl Drop for HeldApart {
    fn drop(&mut self) {
        for part in &self.parts {
            part.set_dumped(part.is_dumped);
        }
    }
}

impl Part {
    fn set_dumped(&self, is_dumped: bool) {
        let advice = match is_dumped {
            true => libc::MADV_DODUMP,
            false => libc::MADV_DONTDUMP,
        };
        // SAFETY: it changes what a core dump holds and nothing read or
        // written there. One unmapped meanwhile is refused, to no harm.
        unsafe { libc::madvise(self.address as *mut c_void, self.len as usize, advice) };
    }
}
