use libcgroups::common::{
    AnyCgroupManager, CgroupConfig, CgroupManager, ControllerOpt as CgroupControllerOpt,
    create_cgroup_manager,
};
use nix::unistd::Pid;
use std::path::{Path, PathBuf};

use super::{Resources, error::*};

pub(crate) struct Manager {
    manager: AnyCgroupManager,
}

impl Manager {
    pub(crate) fn new(slice: &str, scope_prefix: &str, id: &str) -> Result<Self> {
        let manager = create_cgroup_manager(CgroupConfig {
            cgroup_path: PathBuf::from(format!("{slice}:{scope_prefix}:{id}")),
            systemd_cgroup: true,
            container_name: id.to_string(),
        })?;
        Ok(Self { manager })
    }

    /// The scope as a cgroup beneath `parent`, made with no systemd.
    pub(crate) fn beneath(parent: &Path, scope_prefix: &str, id: &str) -> Result<Self> {
        let scope = format!("{scope_prefix}-{id}.scope");
        let manager = create_cgroup_manager(CgroupConfig {
            cgroup_path: Path::new("/").join(parent).join(scope),
            systemd_cgroup: false,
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
