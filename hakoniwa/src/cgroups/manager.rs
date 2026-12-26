use libcgroups::common::{
    AnyCgroupManager, CgroupConfig, CgroupManager, ControllerOpt as CgroupControllerOpt,
    create_cgroup_manager,
};
use nix::unistd::Pid;
use std::path::PathBuf;

use super::{Resources, error::*};

pub(crate) struct Manager {
    manager: AnyCgroupManager,
}

impl Manager {
    /// Asks systemd for the scope, or makes it beneath a slice given as a
    /// cgroup's absolute path without asking anyone.
    pub(crate) fn new(slice: &str, scope_prefix: &str, id: &str) -> Result<Self> {
        let delegated = slice.starts_with('/');
        let cgroup_path = if delegated {
            format!("{slice}/{scope_prefix}-{id}.scope")
        } else {
            format!("{slice}:{scope_prefix}:{id}")
        };
        let manager = create_cgroup_manager(CgroupConfig {
            cgroup_path: PathBuf::from(cgroup_path),
            systemd_cgroup: !delegated,
            container_name: id.to_string(),
        })?;
        Ok(Self { manager })
    }

    pub(crate) fn apply(&self, task: Pid, resources: &Resources) -> Result<()> {
        let opts = CgroupControllerOpt {
            resources: &resources.build()?,
            disable_oom_killer: false,
            oom_score_adj: None,
            freezer_state: None,
        };
        self.manager.add_task(task)?;
        self.manager.apply(&opts)?;
        Ok(())
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        _ = self.manager.remove();
    }
}
