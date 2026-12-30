use crate::util::apply::Apply;
use crate::util::runner;
use anyhow::Context;
use common::constants::{ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE};
use common::types::{ApplyOpts, ApplySummary};
use common::{cmd, info};
use os_types::GurpId;
use std::process::Command;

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

pub(crate) enum Action {
    Run(Command),
    RunWithStdin { cmd: Command, to_stdin: Vec<u8> },
    // WriteFile { path: Utf8PathBuf, contents: Vec<u8>, mode: Option<u32> },
    // CreateDir { path: Utf8PathBuf, mode: Option<u32> },
    // Remove { path: Utf8PathBuf },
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
    pub(crate) fn new(desc: impl Into<String>, action: Action, detail: Option<Detail>) -> Self {
        Self {
            action,
            desc: desc.into(),
            detail,
        }
    }
}

pub(crate) trait Planned {
    type Extant;
    fn id(&self) -> &GurpId;
    fn query(&self) -> anyhow::Result<Self::Extant>;
    fn plan(&self, extant: &Self::Extant) -> Plan;
}

impl<T: Planned> Apply for T {
    fn id(&self) -> &GurpId {
        Planned::id(self)
    }

    fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        crate::util::plan::reconcile(self.plan(&self.query()?), opts)
    }
}

pub fn run_with_stdin(cmd: &mut Command, stdin: &[u8]) -> anyhow::Result<String> {
    let output = runner::exec_with_stdin(cmd, stdin)
        .with_context(|| format!("cannot run {}", common::cmd::to_string(cmd)))?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        anyhow::bail!(runner::log_error(cmd, output))
    }
}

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
        if opts.noop {
            tracing::info!("{} [noop]", desc);
        } else {
            tracing::info!("{}", desc);
        }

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
            _ => todo!(),
        }

        if !opts.noop {
            match action {
                Action::Run(mut cmd) => {
                    run_cmd!(&mut cmd)?;
                    // runner::exec(&mut cmd)?;
                }
                Action::RunWithStdin { mut cmd, to_stdin } => {
                    run_with_stdin(&mut cmd, &to_stdin)?;
                }
                _ => todo!(),
            }
        }
    }

    Ok(ONE_RESOURCE_ONE_CHANGE)
}
