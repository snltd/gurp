use crate::util::{Action, Drift, Plan, Step, plan};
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
    #[serde(default)]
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
        let current_state = self.query()?;
        plan::reconcile(self.plan(current_state.as_ref()), opts)
    }

    fn query(&self) -> anyhow::Result<Option<AggrState>> {
        if !exists(&self.name) {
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
        Step::new(format!("{}: creating", self.name), Action::Run(cmd), None)
    }

    fn plan_align(&self, current: &AggrProps) -> Plan {
        let mut drift = Drift::default();
        drift.check("policy", "-P", &current.policy, &self.props.policy);
        drift.check("lacp_mode", "-L", &current.lacp_mode, &self.props.lacp_mode);
        drift.check(
            "lacp_timer",
            "-T",
            &current.lacp_timer,
            &self.props.lacp_timer,
        );

        if self.props.mac_address.is_some() {
            drift.check_opt(
                "mac_address",
                "-u",
                &current.mac_address,
                &self.props.mac_address,
            );
        }

        if drift.is_empty() {
            return Plan::unchanged(format!("{}: no change", self.name));
        }

        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg("modify-aggr");
        cmd.args(drift.args());
        cmd.arg(&self.name);

        Plan::change(
            format!("{}: modify", self.name),
            vec![Step::new(
                format!("{}: modifying ({})", self.name, drift.summary()),
                Action::Run(cmd),
                None,
            )],
        )
    }
}

impl AggrRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let plan = self.plan(exists(&self.name));
        plan::reconcile(plan, opts)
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
fn exists(name: &LinkName) -> bool {
    cmd_success!(DLADM_BIN, "show-aggr", "-po", "link", name.to_string())
}

fn plan_remove(name: &LinkName) -> Step {
    Step::new(
        format!("{name}: removing"),
        Action::Run(cmd!(DLADM_BIN, "delete-aggr", name)),
        None,
    )
}

fn extended_info() -> anyhow::Result<String> {
    cmd_output!(DLADM_BIN, "show-aggr", "-xpo", "link,port,address")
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
    use crate::util::spec_helper::DoerTest;
    use indoc::indoc;
    use os_types::MacAddress;

    const QUERY_EXISTS: &str = "/usr/sbin/dladm show-aggr -po link aggr0";
    const QUERY_PROPS: &str =
        "/usr/sbin/dladm show-aggr -po link,policy,addrpolicy,lacpactivity,lacptimer";
    const QUERY_LINKS: &str = "/usr/sbin/dladm show-aggr -xpo link,port,address";

    const CREATE_COMMAND: &str = "/usr/sbin/dladm create-aggr -P L2,L3 -L off -T long -u 02:08:20:30:a8:55 -l vioif1 -l vioif2 -l vioif3 aggr0";

    const EXTENDED_OUTPUT: &str = indoc! {
          r#"aggr0::2\:8\:20\:30\:a8\:55
                aggr0:vioif1:2\:8\:20\:5a\:5d\:b0
                aggr0:vioif2:2\:8\:20\:c\:58\:c2
                aggr0:vioif3:2\:8\:20\:64\:e7\:5a"#
    };

    #[test]
    fn ensure_when_aggr_does_not_exist() {
        DoerTest::example("aggr/ensure-aggr0.janet")
            .query_fails(QUERY_EXISTS)
            .logs("aggr0: must create")
            .runs(CREATE_COMMAND)
            .assert::<AggrEnsure>();
    }

    #[test]
    fn ensure_when_aggr_does_not_exist_noop() {
        DoerTest::example("aggr/ensure-aggr0.janet")
            .query_fails(QUERY_EXISTS)
            .logs("aggr0: must create")
            .noop()
            .assert::<AggrEnsure>();
    }

    #[test]
    fn ensure_when_aggr_exists_and_is_correct() {
        DoerTest::example("aggr/ensure-aggr0.janet")
            .query(QUERY_EXISTS, "aggr0")
            .query(QUERY_LINKS, EXTENDED_OUTPUT)
            .query(QUERY_PROPS, "aggr0:L2,L3:auto:off:long")
            .logs("aggr0: correct")
            .no_change()
            .assert::<AggrEnsure>();
    }

    #[test]
    fn ensure_when_aggr_exists_but_links_and_policy_are_incorrect() {
        DoerTest::example("aggr/ensure-aggr0.janet")
            .query(QUERY_EXISTS, "aggr0")
            .query(
                QUERY_LINKS,
                indoc! {
                  r#"aggr0::2\:8\:20\:30\:a8\:55
                        aggr0:vioif1:2\:8\:20\:5a\:5d\:b0
                        aggr0:vioif2:2\:8\:20\:c\:58\:c2"#
                },
            )
            .query(QUERY_PROPS, "aggr0:L2,L3:auto:off:long")
            .runs("/usr/sbin/dladm delete-aggr aggr0")
            .runs( "/usr/sbin/dladm create-aggr -P L2,L3 -L off -T long -u 02:08:20:30:a8:55 -l vioif1 -l vioif2 -l vioif3 aggr0")                                   
            .logs("aggr0: must recreate [incorrect links]")
            .assert::<AggrEnsure>();
    }

    #[test]
    fn ensure_when_aggr_exists_but_mac_address_is_incorrect() {
        DoerTest::example("aggr/ensure-aggr0.janet")
            .query(QUERY_EXISTS, "aggr0")
            .query(
                QUERY_LINKS,
                indoc! {
                  r#"aggr0::2\:8\:20\:5a\:5d\:b0
                        aggr0:vioif1:2\:8\:20\:5a\:5d\:b0
                        aggr0:vioif2:2\:8\:20\:c\:58\:c2
                        aggr0:vioif3:2\:8\:20\:64\:e7\:5a"#
                },
            )
            .query(QUERY_PROPS, "aggr0:L2,L3:auto:off:long")
            .runs("/usr/sbin/dladm modify-aggr -u 02:08:20:30:a8:55 aggr0")
            .logs("aggr0: modifying (mac_address: 02:08:20:5a:5d:b0 -> 02:08:20:30:a8:55)")
            .assert::<AggrEnsure>();
    }

    #[test]
    fn ensure_when_aggr_exists_but_lacp_mode_and_policy_are_incorrect() {
        DoerTest::example("aggr/ensure-aggr0.janet")
            .query(QUERY_EXISTS, "aggr0")
            .query(QUERY_LINKS, EXTENDED_OUTPUT)
            .query(QUERY_PROPS, "aggr0:L4:auto:active:long")
            .runs("/usr/sbin/dladm modify-aggr -P L2,L3 -L off aggr0")
            .logs("modifying (policy: L4 -> L2,L3, lacp_mode: active -> off)")
            .assert::<AggrEnsure>();
    }

    #[test]
    fn remove_when_aggr_does_not_exist() {
        DoerTest::example("aggr/remove-aggr0.janet")
            .query_fails(QUERY_EXISTS)
            .logs("aggr0: does not exist")
            .no_change()
            .assert::<AggrRemove>();
    }

    #[test]
    fn remove_when_aggr_exists() {
        DoerTest::example("aggr/remove-aggr0.janet")
            .query(QUERY_EXISTS, "aggr0")
            .runs("/usr/sbin/dladm delete-aggr aggr0")
            .logs("aggr0: removing")
            .assert::<AggrRemove>();
    }

    #[test]
    fn remove_when_aggr_exists_noop() {
        DoerTest::example("aggr/remove-aggr0.janet")
            .query(QUERY_EXISTS, "aggr0")
            .logs("aggr0: removing [noop]")
            .noop()
            .assert::<AggrRemove>();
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
