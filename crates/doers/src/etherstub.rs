use crate::util::{Action, Plan, Step, plan};
use anyhow::Context;
use common::constants::DLADM_BIN;
use common::types::{ApplyOpts, ApplySummary};
use os_types::{GurpId, LinkName};
use serde::Deserialize;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(PartialEq))]
pub struct EtherstubEnsure {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: LinkName,
}

#[derive(Deserialize, Debug)]
#[cfg_attr(test, derive(PartialEq))]
pub struct EtherstubRemove {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: LinkName,
}

impl EtherstubEnsure {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        plan::reconcile(self.plan(exists(&self.name)?), opts)
    }

    fn plan(&self, exists: bool) -> Plan {
        if exists {
            Plan::unchanged(format!("{}: already exists", self.name))
        } else {
            Plan::change(
                format!("{}: must create", self.name),
                vec![Step::new(
                    format!("{}: creating", self.name),
                    Action::Run(cmd!(DLADM_BIN, "create-etherstub", &self.name)),
                    None,
                )],
            )
        }
    }
}

impl EtherstubRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let plan = self.plan(exists(&self.name)?);
        plan::reconcile(plan, opts)
    }

    fn plan(&self, exists: bool) -> Plan {
        if exists {
            Plan::change(
                format!("{}: must remove", self.name),
                vec![Step::new(
                    format!("{}: removing", self.name),
                    Action::Run(cmd!(DLADM_BIN, "delete-etherstub", &self.name)),
                    None,
                )],
            )
        } else {
            Plan::unchanged(format!("{}: does not exist", self.name))
        }
    }
}

/// Does the given etherstub exist or not?
fn exists(name: &LinkName) -> anyhow::Result<bool> {
    let dladm_output = cmd_output!(DLADM_BIN, "show-etherstub", "-p", "-o", "link")
        .with_context(|| format!("failed to test state of etherstub {name}"))?;

    Ok(dladm_output.lines().any(|l| l == name.to_string()))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::util::spec_helper::DoerTest;

    const QUERY_LIST: &str = "/usr/sbin/dladm show-etherstub -p -o link";

    #[test]
    fn ensure_etherstub_is_created() {
        DoerTest::example("etherstub/ensure-stub0.janet")
            .query(QUERY_LIST, "gurp0")
            .logs("stub0: must create")
            .logs("stub0: creating")
            .runs("/usr/sbin/dladm create-etherstub stub0")
            .assert::<EtherstubEnsure>();
    }

    #[test]
    fn ensure_no_action_when_etherstub_exists() {
        DoerTest::example("etherstub/ensure-stub0.janet")
            .query(QUERY_LIST, "gurp0\nstub0")
            .logs("stub0: already exists")
            .no_change()
            .assert::<EtherstubEnsure>();
    }

    #[test]
    fn ensure_etherstub_is_created_noop() {
        DoerTest::example("etherstub/ensure-stub0.janet")
            .query(QUERY_LIST, "gurp0")
            .logs("stub0: must create")
            .logs("stub0: creating [noop]")
            .noop()
            .assert::<EtherstubEnsure>();
    }

    #[test]
    fn remove_etherstub_does_exist() {
        DoerTest::example("etherstub/remove-stub0.janet")
            .query(QUERY_LIST, "gurp0\nstub0")
            .logs("stub0: must remove")
            .logs("stub0: removing")
            .runs("/usr/sbin/dladm delete-etherstub stub0")
            .assert::<EtherstubRemove>();
    }

    #[test]
    fn remove_etherstub_does_exist_noop() {
        DoerTest::example("etherstub/remove-stub0.janet")
            .query(QUERY_LIST, "gurp0\nstub0")
            .logs("stub0: must remove")
            .logs("stub0: removing [noop]")
            .noop()
            .assert::<EtherstubRemove>();
    }

    #[test]
    fn remove_etherstub_does_not_exist() {
        DoerTest::example("etherstub/remove-stub0.janet")
            .query(QUERY_LIST, "")
            .logs("stub0: does not exist")
            .no_change()
            .assert::<EtherstubRemove>();
    }
}
