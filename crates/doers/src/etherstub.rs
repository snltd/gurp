use crate::executor::execute;
use crate::types::{Plan, Step};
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
        let plan = self.plan(exists(&self.name)?);
        execute(plan, opts)
    }

    fn plan(&self, exists: bool) -> Plan {
        if exists {
            Plan::unchanged(format!("{}: already exists", self.name))
        } else {
            Plan::change(
                format!("{}: must create", self.name),
                vec![Step::new(
                    format!("{}: creating", self.name),
                    cmd!(DLADM_BIN, "create-etherstub", &self.name),
                )],
            )
        }
    }
}

impl EtherstubRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let plan = self.plan(exists(&self.name)?);
        execute(plan, opts)
    }

    fn plan(&self, exists: bool) -> Plan {
        if exists {
            Plan::change(
                format!("{}: must remove", self.name),
                vec![Step::new(
                    format!("{}: removing", self.name),
                    cmd!(DLADM_BIN, "delete-etherstub", &self.name),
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
    use crate::executor::{Canned, DoerTest, DoerTestInput, assert_actions};

    const LIST_ETHERSTUBS: &str = "/usr/sbin/dladm show-etherstub -p -o link";

    #[test]
    fn ensure_etherstub_does_not_exist() {
        assert_actions::<EtherstubEnsure>(DoerTest {
            config: DoerTestInput::Example("etherstub/ensure-stub.janet"),
            query_cmds: &[Canned::Out(LIST_ETHERSTUBS, "stub0")],
            logged: &["newstub0: must create"],
            cmds_run: &["/usr/sbin/dladm create-etherstub newstub0"],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn ensure_etherstub_does_exist() {
        assert_actions::<EtherstubEnsure>(DoerTest {
            config: DoerTestInput::Example("etherstub/ensure-stub.janet"),
            query_cmds: &[Canned::Out(LIST_ETHERSTUBS, "gurp0\nnewstub0")],
            logged: &["newstub0: already exists"],
            cmds_run: &[],
            change_made: false,
            noop: false,
        });
    }

    #[test]
    fn remove_etherstub_does_exist() {
        assert_actions::<EtherstubRemove>(DoerTest {
            config: DoerTestInput::Example("etherstub/remove-stub.janet"),
            query_cmds: &[Canned::Out(LIST_ETHERSTUBS, "gurp0\noldstub0")],
            logged: &["oldstub0: must remove"],
            cmds_run: &["/usr/sbin/dladm delete-etherstub oldstub0"],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn remove_etherstub_does_not_exist() {
        assert_actions::<EtherstubRemove>(DoerTest {
            config: DoerTestInput::Example("etherstub/remove-stub.janet"),
            query_cmds: &[Canned::Out(LIST_ETHERSTUBS, "gurp0")],
            logged: &["oldstub0: does not exist"],
            cmds_run: &[],
            change_made: false,
            noop: false,
        });
    }
}
