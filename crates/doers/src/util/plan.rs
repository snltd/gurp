use crate::util::apply::Apply;
use anyhow::Context;
use common::cmd;
use common::constants::{ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE};
use common::types::{ApplyOpts, ApplySummary};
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

pub(crate) struct Step {
    pub desc: String,
    pub cmd: Command,
}

impl Step {
    pub fn new(desc: impl Into<String>, cmd: Command) -> Self {
        Self {
            desc: desc.into(),
            cmd,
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

pub(crate) fn reconcile(plan: Plan, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
    if plan.steps.is_empty() {
        tracing::debug!("{}", plan.finding);
        return Ok(ONE_RESOURCE_NO_CHANGE);
    }

    tracing::info!("{}", plan.finding);

    for Step { desc, mut cmd } in plan.steps {
        if opts.noop {
            tracing::info!("{} [noop]", desc);
            tracing::debug!(command = cmd::to_string(&cmd));
        } else {
            tracing::info!("{}", desc);
            tracing::debug!(command = cmd::to_string(&cmd));
            run_cmd!(&mut cmd)
                .with_context(|| format!("failed to run {}", cmd::to_string(&cmd)))?;
        }
    }

    Ok(ONE_RESOURCE_ONE_CHANGE)
}
