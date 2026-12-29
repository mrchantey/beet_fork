//! In a process of its own, whose every bare fork is refused.
#[cfg(test)]
mod fork_test {
    use nix::errno::Errno;
    use nix::unistd::{self, ForkResult};
    use procfs::process::{Process, VmFlags};
    use procfs::{Current, Meminfo};

    use hakoniwa::Container;

    /// Maps a quarter more than the machine's memory and swap, none of it
    /// touched, answering where.
    fn map_past_memory() -> u64 {
        let meminfo = Meminfo::current().unwrap();
        let quarter =
            ((meminfo.mem_total + meminfo.swap_total) / 4).next_multiple_of(1 << 21) as usize;
        // Given in quarters, since no one of them may be refused. The kernel
        // then keeps them as one.
        unsafe {
            let start = libc::mmap(
                std::ptr::null_mut(),
                quarter * 5,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            );
            assert_ne!(start, libc::MAP_FAILED);
            for part in 0..5 {
                let access = libc::PROT_READ | libc::PROT_WRITE;
                assert_eq!(
                    libc::mprotect(start.byte_add(part * quarter), quarter, access),
                    0
                );
            }
            start as u64
        }
    }

    /// The mapping holding `address`: where it ends, and whether a core dump
    /// leaves it out.
    fn mapping(address: u64) -> (u64, bool) {
        let maps = Process::myself().unwrap().smaps().unwrap();
        let map = maps
            .into_iter()
            .find(|map| (map.address.0..map.address.1).contains(&address))
            .unwrap();
        (
            map.address.1,
            map.extension.vm_flags.contains(VmFlags::DD),
        )
    }

    #[test]
    fn test_spawn_beside_a_mapping_past_memory() {
        let start = map_past_memory();
        let before = mapping(start);

        // The mapping is one that bites, unless this kernel refuses none.
        let overcommit = std::fs::read_to_string("/proc/sys/vm/overcommit_memory").unwrap();
        if overcommit.trim() != "1" {
            match unsafe { unistd::fork() } {
                Ok(ForkResult::Child) => unsafe { libc::_exit(0) },
                forked => assert_eq!(forked.unwrap_err(), Errno::ENOMEM),
            }
        }

        let output = Container::new()
            .rootfs("/")
            .unwrap()
            .command("/bin/echo")
            .arg("started")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", output.status.reason);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "started\n");

        // It is one mapping again, with whatever was since mapped beside it.
        let after = mapping(start);
        assert!(after.0 >= before.0);
        assert_eq!(after.1, before.1);
    }
}
