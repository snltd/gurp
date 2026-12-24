use crate::executor::execute;
use crate::types::{Plan, Step};
use anyhow::Context;
use common::constants::DLADM_BIN;
use common::types::{ApplyOpts, ApplySummary};
use os_types::{GurpId, LinkName, MacAddress};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::process::Command;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(PartialEq))]
pub struct AggrEnsure {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: LinkName,
    pub links: BTreeSet<LinkName>,
    #[serde(flatten)]
    pub props: AggrProps,
}

#[derive(Deserialize, Debug)]
struct AggrState {
    links: BTreeSet<LinkName>,
    props: AggrProps,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub struct AggrProps {
    pub policy: String,
    pub lacp_mode: String,
    pub lacp_timer: String,
    pub mac_address: Option<MacAddress>,
}

#[derive(Deserialize, Debug)]
#[cfg_attr(test, derive(PartialEq))]
pub struct AggrRemove {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: LinkName,
}

impl AggrEnsure {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let extant = self.query()?; // all the I/O
        execute(self.plan(extant.as_ref()), opts) // pure
    }

    fn query(&self) -> anyhow::Result<Option<AggrState>> {
        if !exists(&self.name)? {
            return Ok(None);
        }

        let info = raw_aggr_info().with_context(|| format!("cannot get info for {}", self.name))?;
        let extended_info = extended_info()
            .with_context(|| format!("cannot get extended info for {}", self.name))?;
        let links = links(&extended_info);

        let mac_address = if self.props.mac_address.is_some() {
            Some(mac_address(&extended_info)?)
        } else {
            None
        };

        let props = aggr_props(&info, mac_address, &self.name)
            .with_context(|| format!("cannot get props for {}", self.name))?;

        Ok(Some(AggrState { links, props }))
    }

    fn plan(&self, current: Option<&AggrState>) -> Plan {
        match current {
            None => Plan::change(
                format!("{}: must create", self.name),
                vec![self.step_create()],
            ),
            // To change the links we need to destroy and re-create the aggr
            Some(s) if s.links != self.links => Plan::change(
                format!("{}: must recreate [incorrect links]", self.name),
                vec![plan_remove(&self.name), self.step_create()],
            ),
            Some(s) if s.props != self.props => self.plan_align(&s.props),
            Some(_) => Plan::unchanged(format!("{}: correct", self.name)),
        }
    }

    fn step_create(&self) -> Step {
        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg("create-aggr");
        cmd.args(["-P", &self.props.policy]);
        cmd.args(["-L", &self.props.lacp_mode]);
        cmd.args(["-T", &self.props.lacp_timer]);

        if let Some(mac_addr) = &self.props.mac_address {
            cmd.args(["-u", &mac_addr.to_string()]);
        }

        for link in &self.links {
            cmd.args(["-l", &link.to_string()]);
        }

        cmd.arg(&self.name);

        Step::new(format!("{}: creating", self.name), cmd)
    }

    fn plan_align(&self, current: &AggrProps) -> Plan {
        let mut change_str = format!("{}: modify", self.name);
        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg("modify-aggr");

        if current.policy != self.props.policy {
            change_str.push_str(&format!(
                " policy: {} -> {}",
                current.policy, self.props.policy
            ));
            cmd.args(["-P", &self.props.policy]);
        }

        if current.lacp_mode != self.props.lacp_mode {
            change_str.push_str(&format!(
                " lacp_mode: {} -> {}",
                current.lacp_mode, self.props.lacp_mode
            ));
            cmd.args(["-L", &self.props.lacp_mode]);
        }

        if current.lacp_timer != self.props.lacp_timer {
            change_str.push_str(&format!(
                " lacp_timer: {} -> {}",
                current.lacp_timer, self.props.lacp_timer
            ));
            cmd.args(["-L", &self.props.lacp_timer]);
        }

        if current.mac_address != self.props.mac_address
            && let Some(mac_address) = self.props.mac_address
        {
            change_str.push_str(&format!(
                " mac_address: {} -> {}",
                current.mac_address.unwrap(), // safe
                mac_address
            ));
            cmd.args(["-u", &mac_address.to_string()]);
        }

        cmd.arg(&self.name);

        Plan::change(
            format!("{}: modify", self.name),
            vec![Step::new(change_str, cmd)],
        )
    }
}

impl AggrRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let plan = self.plan(exists(&self.name)?);
        execute(plan, opts)
    }

    fn plan(&self, exists: bool) -> Plan {
        if exists {
            Plan::change(
                format!("{}: must remove", self.name),
                vec![plan_remove(&self.name)],
            )
        } else {
            Plan::unchanged(format!("{}: does not exist", self.name))
        }
    }
}

/// Does the given aggr exist?
fn exists(name: &LinkName) -> anyhow::Result<bool> {
    cmd_success!(DLADM_BIN, "show-aggr", "-po", "link", name.to_string())
}

fn plan_remove(name: &LinkName) -> Step {
    Step::new(
        format!("{name}: removing"),
        cmd!(DLADM_BIN, "delete-aggr", name),
    )
}

fn extended_info() -> anyhow::Result<String> {
    cmd_output!(DLADM_BIN, "show-aggr", "-xpo", "link,port,address")
        .context("cannot get aggr link info")
}

fn links(raw_link_info: &str) -> BTreeSet<LinkName> {
    raw_link_info
        .lines()
        .filter_map(|l| {
            let mut chunks = l.splitn(3, ":");

            if let Some(_aggr) = chunks.next()
                && let Some(link) = chunks.next()
                && !link.is_empty()
                && let Some(link_name) = LinkName::new(link).ok()
            {
                Some(LinkName::new(link_name.to_string()).unwrap())
            } else {
                None
            }
        })
        .collect()
}

fn mac_address(raw_link_info: &str) -> anyhow::Result<MacAddress> {
    let line = raw_link_info
        .lines()
        .next()
        .context("no information in raw extended info")?;

    let raw_addr = line
        .splitn(2, "::")
        .last()
        .context("no MAC address in extended info")?
        .replace('\\', "");

    println!("{raw_addr}");
    MacAddress::try_from(raw_addr).context("cannot parse MAC address")
}

fn raw_aggr_info() -> anyhow::Result<String> {
    cmd_output!(
        DLADM_BIN,
        "show-aggr",
        "-po",
        "link,policy,addrpolicy,lacpactivity,lacptimer"
    )
    .context("cannot get list of aggrs")
}

fn aggr_props(
    raw_info: &str,
    mac_address: Option<MacAddress>,
    name: &LinkName,
) -> Option<AggrProps> {
    if let Some(aggr_row) = raw_info
        .lines()
        .find(|l| l.starts_with(&format!("{name}:")))
    {
        let mut chunks = aggr_row.split(":");
        chunks.next();

        if let Some(policy) = chunks.next()
            && let Some(_addr_policy) = chunks.next()
            && let Some(lacp_mode) = chunks.next()
            && let Some(lacp_timer) = chunks.next()
        {
            Some(AggrProps {
                policy: policy.to_owned(),
                lacp_mode: lacp_mode.to_owned(),
                lacp_timer: lacp_timer.to_owned(),
                mac_address,
            })
        } else {
            None
        }
    } else {
        None
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::executor::{Canned, DoerTest, DoerTestInput, assert_actions};
    use indoc::indoc;
    use os_types::MacAddress;

    const CREATE_COMMAND: &str = "/usr/sbin/dladm create-aggr -P L2,L3 -L off -T long -u 02:08:20:30:a8:55 -l vioif1 -l vioif2 -l vioif3 aggr0";

    const EXTENDED_OUTPUT: &str = indoc! {
          r#"aggr0::2\:8\:20\:30\:a8\:55
                aggr0:vioif1:2\:8\:20\:5a\:5d\:b0
                aggr0:vioif2:2\:8\:20\:c\:58\:c2
                aggr0:vioif3:2\:8\:20\:64\:e7\:5a"#
    };

    #[test]
    fn ensure_when_aggr_does_not_exist() {
        assert_actions::<AggrEnsure>(DoerTest {
            config: DoerTestInput::Example("aggr/ensure-aggr0.janet"),
            query_cmds: &[Canned::Fail("/usr/sbin/dladm show-aggr -po link aggr0")],
            logged: &["aggr0: must create"],
            cmds_run: &[CREATE_COMMAND],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_aggr_does_not_exist_noop() {
        assert_actions::<AggrEnsure>(DoerTest {
            config: DoerTestInput::Example("aggr/ensure-aggr0.janet"),
            query_cmds: &[Canned::Fail("/usr/sbin/dladm show-aggr -po link aggr0")],
            logged: &["aggr0: must create"],
            cmds_run: &[],
            change_made: true,
            noop: true,
        });
    }

    #[test]
    fn ensure_when_aggr_exists_and_is_correct() {
        assert_actions::<AggrEnsure>(DoerTest {
            config: DoerTestInput::Example("aggr/ensure-aggr0.janet"),
            query_cmds: &[
                Canned::Out("/usr/sbin/dladm show-aggr -po link aggr0", "aggr0"),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -xpo link,port,address",
                    EXTENDED_OUTPUT,
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -po link,policy,addrpolicy,lacpactivity,lacptimer",
                    "aggr0:L2,L3:auto:off:long",
                ),
            ],
            logged: &["aggr0: correct"],
            cmds_run: &[],
            change_made: false,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_aggr_exists_but_links_and_policy_are_incorrect() {
        assert_actions::<AggrEnsure>(DoerTest {
            config: DoerTestInput::Example("aggr/ensure-aggr0.janet"),
            query_cmds: &[
                Canned::Out("/usr/sbin/dladm show-aggr -po link aggr0", "aggr0"),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -xpo link,port,address",
                    indoc! {
                      r#"aggr0::2\:8\:20\:5a\:5d\:b0
                            aggr0:vioif1:2\:8\:20\:5a\:5d\:b0
                            aggr0:vioif2:2\:8\:20\:c\:58\:c2"#
                    },
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -po link,policy,addrpolicy,lacpactivity,lacptimer",
                    "aggr0:L4:auto:off:long",
                ),
            ],
            logged: &["aggr0: must recreate [incorrect links]"],
            cmds_run: &["/usr/sbin/dladm delete-aggr aggr0", CREATE_COMMAND],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_aggr_exists_but_mac_address_is_incorrect() {
        assert_actions::<AggrEnsure>(DoerTest {
            config: DoerTestInput::Example("aggr/ensure-aggr0.janet"),
            query_cmds: &[
                Canned::Out("/usr/sbin/dladm show-aggr -po link aggr0", "aggr0"),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -xpo link,port,address",
                    indoc! {
                      r#"aggr0::2\:8\:20\:5a\:5d\:b0
                            aggr0:vioif1:2\:8\:20\:5a\:5d\:b0
                            aggr0:vioif2:2\:8\:20\:c\:58\:c2
                            aggr0:vioif3:2\:8\:20\:64\:e7\:5a"#
                    },
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -po link,policy,addrpolicy,lacpactivity,lacptimer",
                    "aggr0:L2,L3:auto:off:long",
                ),
            ],
            logged: &["aggr0: modify mac_address: 02:08:20:5a:5d:b0 -> 02:08:20:30:a8:55"],
            cmds_run: &["/usr/sbin/dladm modify-aggr -u 02:08:20:30:a8:55 aggr0"],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_aggr_exists_but_lacp_mode_and_policy_are_incorrect() {
        assert_actions::<AggrEnsure>(DoerTest {
            config: DoerTestInput::Example("aggr/ensure-aggr0.janet"),
            query_cmds: &[
                Canned::Out("/usr/sbin/dladm show-aggr -po link aggr0", "aggr0"),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -xpo link,port,address",
                    EXTENDED_OUTPUT,
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-aggr -po link,policy,addrpolicy,lacpactivity,lacptimer",
                    "aggr0:L4:auto:active:long",
                ),
            ],
            logged: &["aggr0: modify policy: L4 -> L2,L3 lacp_mode: active -> off"],
            cmds_run: &["/usr/sbin/dladm modify-aggr -P L2,L3 -L off aggr0"],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn remove_when_aggr_does_not_exist() {
        assert_actions::<AggrRemove>(DoerTest {
            config: DoerTestInput::Example("aggr/remove-aggr1.janet"),
            query_cmds: &[Canned::Fail("/usr/sbin/dladm show-aggr -po link aggr1")],
            logged: &["aggr1: does not exist"],
            cmds_run: &[],
            change_made: false,
            noop: false,
        });
    }

    #[test]
    fn remove_when_aggr_exists() {
        assert_actions::<AggrRemove>(DoerTest {
            config: DoerTestInput::Example("aggr/remove-aggr1.janet"),
            query_cmds: &[Canned::Out(
                "/usr/sbin/dladm show-aggr -po link aggr1",
                "aggr1",
            )],
            logged: &["aggr1: removing"],
            cmds_run: &["/usr/sbin/dladm delete-aggr aggr1"],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn remove_when_aggr_exists_noop() {
        assert_actions::<AggrRemove>(DoerTest {
            config: DoerTestInput::Example("aggr/remove-aggr1.janet"),
            query_cmds: &[Canned::Out(
                "/usr/sbin/dladm show-aggr -po link aggr1",
                "aggr1",
            )],
            logged: &["aggr1: removing [noop]"],
            cmds_run: &[],
            change_made: true,
            noop: true,
        });
    }

    #[test]
    fn links_are_extracted_correctly() {
        assert_eq!(
            BTreeSet::from([
                LinkName::new("vioif1").unwrap(),
                LinkName::new("vioif3").unwrap(),
                LinkName::new("vioif2").unwrap()
            ]),
            links(EXTENDED_OUTPUT)
        );

        assert_eq!(BTreeSet::new(), links(""));
    }

    #[test]
    fn mac_address_is_extracted_correctly() {
        assert_eq!(
            MacAddress::try_from("2:8:20:30:a8:55").unwrap(),
            mac_address(EXTENDED_OUTPUT).unwrap()
        );
    }

    #[test]
    fn props_are_extracted_correctly() {
        let raw_output = indoc! {
           "aggr0:L4:auto:off:short
            aggr1:L2:auto:active:long",
        };

        assert_eq!(
            AggrProps {
                policy: "L4".to_owned(),
                lacp_timer: "short".to_owned(),
                lacp_mode: "off".to_owned(),
                mac_address: None,
            },
            aggr_props(raw_output, None, &LinkName::new("aggr0").unwrap(),).unwrap()
        );

        assert_eq!(
            AggrProps {
                policy: "L2".to_owned(),
                lacp_timer: "long".to_owned(),
                lacp_mode: "active".to_owned(),
                mac_address: Some(MacAddress::try_from("02:08:20:5a:5d:b0").unwrap()),
            },
            aggr_props(
                raw_output,
                Some(MacAddress::try_from("2:8:20:5a:5d:b0").unwrap()),
                &LinkName::new("aggr1").unwrap(),
            )
            .unwrap()
        );

        assert_eq!(
            None,
            aggr_props(raw_output, None, &LinkName::new("aggr2").unwrap())
        );
    }
}
