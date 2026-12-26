use libcgroups::common::{
    AnyCgroupManager, CgroupConfig, CgroupManager, ControllerOpt as CgroupControllerOpt,
    DEFAULT_CGROUP_ROOT, create_cgroup_manager,
};
use nix::unistd::Pid;
use oci_spec::runtime::LinuxResources;
use std::path::{Path, PathBuf};
use std::{fs, io};

use super::{Resources, error::*};

pub(crate) struct Manager {
    manager: AnyCgroupManager,
    /// The scope's own directory, where it is made without systemd.
    delegated: Option<PathBuf>,
}

impl Manager {
    /// Asks systemd for the scope, or makes it beneath a slice given as a
    /// cgroup's absolute path without asking anyone.
    pub(crate) fn new(slice: &str, scope_prefix: &str, id: &str) -> Result<Self> {
        let scope = slice
            .strip_prefix('/')
            .map(|slice| format!("{slice}/{scope_prefix}-{id}.scope"));
        let cgroup_path = match &scope {
            Some(scope) => format!("/{scope}"),
            None => format!("{slice}:{scope_prefix}:{id}"),
        };
        let manager = create_cgroup_manager(CgroupConfig {
            cgroup_path: PathBuf::from(cgroup_path),
            systemd_cgroup: scope.is_none(),
            container_name: id.to_string(),
        })?;
        let delegated = scope.map(|scope| Path::new(DEFAULT_CGROUP_ROOT).join(scope));
        Ok(Self { manager, delegated })
    }

    pub(crate) fn apply(&self, task: Pid, resources: &Resources) -> Result<()> {
        let built = resources.build()?;
        let opts = CgroupControllerOpt {
            resources: &built,
            disable_oom_killer: false,
            oom_score_adj: None,
            freezer_state: None,
        };
        self.manager.add_task(task)?;
        self.manager.apply(&opts)?;
        if let Some(scope) = &self.delegated {
            Self::deny_swap(scope, &built)?;
        }
        resources.apply_oom(task)?;
        Ok(())
    }

    /// Writes the 0 of a swap limit no larger than the memory limit, which
    /// libcgroups takes for no limit at all. Systemd is given it as one.
    fn deny_swap(scope: &Path, resources: &LinuxResources) -> Result<()> {
        let Some(memory) = resources.memory() else {
            return Ok(());
        };
        if memory.limit().is_none_or(|limit| limit <= 0) || memory.swap() != memory.limit() {
            return Ok(());
        }
        match fs::write(scope.join("memory.swap.max"), "0") {
            // a kernel without swap has no such file
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            result => Ok(result?),
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        _ = self.manager.remove();
    }
}
