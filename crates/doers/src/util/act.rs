// use crate::util::apply::Apply;
use crate::util::{Action, Plan, Step};
use anyhow::Context;
use common::constants::{ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE};
use common::types::{ApplyOpts, ApplySummary};
use common::{cmd, info};
use nix::unistd::{Gid, Uid};
use util::file::FromSource;
// use os_types::GurpId;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use util::archive;

// pub(crate) trait Planned {
//     type Extant;
//     fn id(&self) -> &GurpId;
//     fn query(&self) -> anyhow::Result<Self::Extant>;
//     fn plan(&self, extant: &Self::Extant) -> Plan;
// }

// impl<T: Planned> Apply for T {
//     fn id(&self) -> &GurpId {
//         Planned::id(self)
//     }

//     fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
//         reconcile(self.plan(&self.query()?), opts)
//     }
// }

pub(crate) fn reconcile(plan: Plan, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
    if plan.steps.is_empty() {
        tracing::debug!("{}", plan.finding);
        return Ok(ONE_RESOURCE_NO_CHANGE);
    }

    tracing::info!("{}", plan.finding);

    for Step {
        desc,
        action,
        detail,
    } in plan.steps
    {
        // Log the step description
        if opts.noop {
            tracing::info!("{} [noop]", desc);
        } else {
            tracing::info!("{}", desc);
        }

        // If there is detail, which would be a config file and/or a diff, print them
        if let Some(detail) = detail {
            if opts.output.dump_configs {
                info::dump_config(&detail.config, detail.description.as_deref(), &opts.output);
            }

            if opts.output.dump_diffs
                && let Some(original) = detail.original
            {
                info::dump_diff(
                    &original,
                    &detail.config,
                    detail.description.as_deref(),
                    &opts.output,
                );
            }
        }

        // Additional logging for commands
        match action {
            Action::Run(ref cmd) => tracing::debug!(command = cmd::to_string(cmd)),
            Action::RunWithStdin {
                ref cmd,
                ref to_stdin,
            } => {
                tracing::debug!(
                    command = cmd::to_string(cmd),
                    stdin = String::from_utf8_lossy(to_stdin).to_string()
                );
            }
            _ => (),
        }

        // Early exit for a no-op
        if opts.noop {
            continue;
        }

        match action {
            Action::CreateDir(path) => {
                fs::create_dir_all(&path)?;
            }
            Action::RemoveDir(path) => {
                fs::remove_dir_all(&path)?;
            }
            Action::Run(mut cmd) => {
                run_cmd!(&mut cmd)?;
            }
            Action::RunWithStdin { mut cmd, to_stdin } => {
                run_with_stdin(&mut cmd, &to_stdin)?;
            }
            Action::SetMode { path, mode } => {
                fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
            }
            Action::SetOwnerAndGroup { path, owner, group } => {
                nix::unistd::chown(
                    path.as_std_path(),
                    Some(Uid::from_raw(owner)),
                    Some(Gid::from_raw(group)),
                )?;
            }
            Action::UnpackArchive {
                target_dir,
                archive,
                checksum,
            } => {
                archive::unpack(
                    &FromSource::from(archive),
                    &target_dir,
                    checksum.as_ref(),
                    opts,
                )?;
            }
        }
    }

    // Multiple steps still only mean a single change
    Ok(ONE_RESOURCE_ONE_CHANGE)
}

pub fn run_with_stdin(cmd: &mut Command, stdin: &[u8]) -> anyhow::Result<String> {
    let output = macros::runner::exec_with_stdin(cmd, stdin)
        .with_context(|| format!("cannot run {}", common::cmd::to_string(cmd)))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        anyhow::bail!(macros::runner::log_error(cmd, output))
    }
}
