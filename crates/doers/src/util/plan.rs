use crate::util::helpers::Perms;
use camino::{Utf8Path, Utf8PathBuf};
use std::process::Command;
use util::checksum::Checksum;

pub(crate) struct Plan {
    /// What was found when looking at the system, logged at debug so we can say "nothing to do"
    pub finding: String,
    pub steps: Vec<Step>,
}

impl Plan {
    pub fn unchanged(finding: impl Into<String>) -> Self {
        Self {
            finding: finding.into(),
            steps: Vec::new(),
        }
    }

    pub fn change(finding: impl Into<String>, steps: Vec<Step>) -> Self {
        Self {
            finding: finding.into(),
            steps,
        }
    }
}

#[derive(Debug)]
pub struct PermPlan {
    pub current: Option<Perms>,
    pub desired: Perms,
}

pub(crate) enum Action {
    Run(Command),
    RunWithStdin {
        cmd: Command,
        to_stdin: Vec<u8>,
    },
    CreateDir(Utf8PathBuf),
    UnpackArchive {
        target_dir: Utf8PathBuf,
        archive: String,
        checksum: Option<Checksum>,
    },
    RemoveDir(Utf8PathBuf),
    // WriteFile { path: Utf8PathBuf, contents: Vec<u8>, mode: Option<u32> },
    // RemoveFile(Utf8PathBuf),
    SetOwnerAndGroup {
        path: Utf8PathBuf,
        owner: u32,
        group: u32,
    },
    SetMode {
        path: Utf8PathBuf,
        mode: u32,
    },
}

pub(crate) struct Detail {
    pub(crate) config: String,
    pub(crate) description: Option<String>,
    pub(crate) original: Option<String>,
}

pub(crate) struct Step {
    pub(crate) action: Action,
    pub(crate) desc: String,
    pub(crate) detail: Option<Detail>,
}

impl Step {
    /// Create a step containing a descrtipion, an action, and an optional detail
    pub(crate) fn new(desc: impl Into<String>, action: Action, detail: Option<Detail>) -> Self {
        Self {
            action,
            desc: desc.into(),
            detail,
        }
    }
}

pub(crate) fn plan_perms(path: &Utf8Path, perms: &PermPlan) -> Plan {
    if let Some(current) = &perms.current {
        if *current == perms.desired {
            Plan::unchanged("{}: correct perms and owners")
        } else {
            let mut steps = Vec::new();

            if current.mode != perms.desired.mode {
                steps.push(Step::new(
                    format!("{}: correct mode", path),
                    Action::SetMode {
                        path: path.to_owned(),
                        mode: perms.desired.mode,
                    },
                    None,
                ));
            }

            let mut changes = Vec::new();

            if current.owner != perms.desired.owner {
                changes.push(format!(
                    "owner: {} -> {}",
                    current.owner, perms.desired.owner
                ));
            };

            if current.group != perms.desired.group {
                changes.push(format!(
                    "group: {} -> {}",
                    current.group, perms.desired.group
                ));
            };

            if !changes.is_empty() {
                steps.push(Step::new(
                    format!("{}: must correct ownership ({})", path, changes.join(", ")),
                    Action::SetOwnerAndGroup {
                        path: path.to_owned(),
                        owner: perms.desired.owner,
                        group: perms.desired.group,
                    },
                    None,
                ));
            }

            Plan::change(format!("{path}: must correct metadata"), steps)
        }
    } else {
        Plan::change(
            format!("{path}: set metadata"),
            vec![
                Step::new(
                    format!("{path}: set mode to {}", perms.desired.mode),
                    Action::SetMode {
                        path: path.to_owned(),
                        mode: perms.desired.mode,
                    },
                    None,
                ),
                Step::new(
                    format!(
                        "{path}: correct ownership (owner = {}, group = {})",
                        perms.desired.owner, perms.desired.group
                    ),
                    Action::SetOwnerAndGroup {
                        path: path.to_owned(),
                        owner: perms.desired.owner,
                        group: perms.desired.group,
                    },
                    None,
                ),
            ],
        )
    }
}
