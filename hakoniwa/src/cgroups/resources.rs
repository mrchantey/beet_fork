use super::{Cpu, Memory, Pids, error::*};

/// Control groups resources builder.
#[derive(Clone, Default, Debug)]
pub struct Resources {
    cpu: Option<Cpu>,
    memory: Option<Memory>,
    pids: Option<Pids>,
    oom_score_adj: Option<i32>,
    oom_group: bool,
}

impl Resources {
    /// Sets the cgroup cpu.
    pub fn cpu(&mut self, cpu: Cpu) -> &mut Self {
        self.cpu = Some(cpu);
        self
    }

    /// Sets the cgroup memory.
    pub fn memory(&mut self, memory: Memory) -> &mut Self {
        self.memory = Some(memory);
        self
    }

    /// Sets the cgroup pids.
    pub fn pids(&mut self, pids: Pids) -> &mut Self {
        self.pids = Some(pids);
        self
    }

    /// Sets how readily the kernel kills the processes when memory runs out,
    /// from -1000 to 1000. An unprivileged process may only raise it.
    ///
    /// /proc/pid/oom_score_adj = OOMScoreAdjust (systemd)
    pub fn oom_score_adj(&mut self, val: i32) -> &mut Self {
        self.oom_score_adj = Some(val);
        self
    }

    /// Kills every process in the cgroup when the kernel kills one of them for
    /// want of memory. Has no v1 equivalent.
    ///
    /// memory.oom.group (v2) = OOMPolicy=kill (systemd)
    pub fn oom_group(&mut self, val: bool) -> &mut Self {
        self.oom_group = val;
        self
    }

    /// Applies what the runtime spec's resources have no field for to `task`,
    /// already in its cgroup, and so to all it forks from then on.
    pub(crate) fn apply_oom(&self, task: nix::unistd::Pid) -> std::io::Result<()> {
        if let Some(val) = self.oom_score_adj {
            std::fs::write(format!("/proc/{task}/oom_score_adj"), val.to_string())?;
        }
        if self.oom_group {
            let cgroup = std::fs::read_to_string(format!("/proc/{task}/cgroup"))?;
            let path = cgroup
                .lines()
                .find_map(|line| line.strip_prefix("0::/"))
                .ok_or_else(|| std::io::Error::other("no v2 cgroup"))?;
            let cgroup = std::path::Path::new("/sys/fs/cgroup").join(path);
            std::fs::write(cgroup.join("memory.oom.group"), "1")?;
        }
        Ok(())
    }

    /// Build.
    pub(crate) fn build(&self) -> Result<oci_spec::runtime::LinuxResources> {
        let mut builder = oci_spec::runtime::LinuxResourcesBuilder::default();
        if let Some(res) = &self.cpu {
            builder = builder.cpu(res.build()?);
        }
        if let Some(res) = &self.memory {
            builder = builder.memory(res.build()?);
            let unified: std::collections::HashMap<_, _> = res.unified().collect();
            if !unified.is_empty() {
                builder = builder.unified(unified);
            }
        }
        if let Some(res) = &self.pids {
            builder = builder.pids(res.build()?);
        }
        Ok(builder.build()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_memory_high_is_unified() {
        let mut memory = Memory::default();
        memory.limit(2048).high(1024);
        let mut resources = Resources::default();
        resources.memory(memory);

        let resources = resources.build().unwrap();
        let unified = resources.unified().as_ref().unwrap();
        assert_eq!(unified.get("memory.high").unwrap(), "1024");
        assert_eq!(resources.memory().unwrap().limit(), Some(2048));
    }

    #[test]
    fn test_no_unified_without_memory_high() {
        let mut resources = Resources::default();
        resources.memory(Memory::default());
        assert!(resources.build().unwrap().unified().is_none());
    }
}
