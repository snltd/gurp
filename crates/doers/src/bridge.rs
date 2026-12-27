use crate::util::{Drift, Plan, Step, plan};
use anyhow::{Context, ensure};
use common::constants::DLADM_BIN;
use common::types::{ApplyOpts, ApplySummary};
use os_types::{BridgeName, GurpId, LinkName};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt::Debug;
use std::process::Command;
use util::display;

#[derive(Deserialize, Debug)]
#[cfg_attr(test, derive(PartialEq))]
#[serde(rename_all = "kebab-case")]
pub struct BridgeEnsure {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: BridgeName,
    #[serde(default)]
    pub links: BTreeSet<LinkName>,
    #[serde(flatten)]
    pub props: BridgeProps,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub struct BridgeProps {
    pub protect: String,
    pub priority: u16,
    pub max_age: u8,
    pub hello_time: u8,
    pub forward_delay: u8,
    pub force_protocol: u8,
}

#[derive(Deserialize, Debug)]
struct BridgeState {
    links: BTreeSet<LinkName>,
    props: BridgeProps,
}

#[derive(Deserialize, Debug, PartialEq)]
pub struct BridgeRemove {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: BridgeName,
}

impl BridgeEnsure {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let current_state = query(&self.name)?;
        plan::reconcile(self.plan(current_state.as_ref()), opts)
    }

    fn plan(&self, current: Option<&BridgeState>) -> Plan {
        match current {
            None => Plan::change(
                format!("{}: must create", self.name),
                vec![self.step_create()],
            ),
            Some(s) if s.links == self.links && s.props == self.props => {
                Plan::unchanged(format!("{}: correct", self.name))
            }
            Some(s) => Plan::change(
                format!("{}: modify", self.name),
                vec![
                    self.step_align_props(&s.props),
                    self.steps_align_links(&s.links),
                ]
                .into_iter()
                .flatten()
                .collect(),
            ),
        }
    }

    fn step_create(&self) -> Step {
        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg("create-bridge");
        cmd.args(["-P", &self.props.protect]);
        cmd.args(["-p", &self.props.priority.to_string()]);
        cmd.args(["-m", &self.props.max_age.to_string()]);
        cmd.args(["-h", &self.props.hello_time.to_string()]);
        cmd.args(["-d", &self.props.forward_delay.to_string()]);
        cmd.args(["-f", &self.props.force_protocol.to_string()]);

        for link in &self.links {
            cmd.args(["-l", &link.to_string()]);
        }

        cmd.arg(&self.name);
        Step::new(format!("{}: creating", self.name), cmd)
    }

    fn step_align_props(&self, current_props: &BridgeProps) -> Vec<Step> {
        let c = current_props;
        let p = &self.props;

        let mut drift = Drift::default();
        drift.check("protect", "-P", &c.protect, &p.protect);
        drift.check("priority", "-p", &c.priority, &p.priority);
        drift.check("max_age", "-m", &c.max_age, &p.max_age);
        drift.check("hello_time", "-h", &c.hello_time, &p.hello_time);
        drift.check("forward_delay", "-d", &c.forward_delay, &p.forward_delay);
        drift.check("force_protocol", "-f", &c.force_protocol, &p.force_protocol);

        if drift.is_empty() {
            return Vec::new();
        }

        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg("modify-bridge");
        cmd.args(drift.args());
        cmd.arg(&self.name);

        vec![Step::new(
            format!("{}: modifying ({})", self.name, drift.summary()),
            cmd,
        )]
    }

    fn steps_align_links(&self, current_links: &BTreeSet<LinkName>) -> Vec<Step> {
        let mut ret = Vec::new();

        if &self.links == current_links {
            return ret;
        }

        let add_links: Vec<_> = self.links.difference(current_links).cloned().collect();
        let remove_links: Vec<_> = current_links.difference(&self.links).cloned().collect();

        if !add_links.is_empty() {
            ret.push(self.link_align_step("add", add_links));
        }

        if !remove_links.is_empty() {
            ret.push(self.link_align_step("remove", remove_links));
        }

        ret
    }

    fn link_align_step(&self, action: &str, delta: Vec<LinkName>) -> Step {
        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg(format!("{action}-bridge"));

        for link_name in &delta {
            cmd.args(["-l", &link_name.to_string()]);
        }

        cmd.arg(self.name.to_string());

        Step::new(
            format!(
                "{}: {action} bridge links ({})",
                self.name,
                display::join_display(delta, ", ")
            ),
            cmd,
        )
    }
}

fn query(name: &BridgeName) -> anyhow::Result<Option<BridgeState>> {
    if !exists(name) {
        return Ok(None);
    }

    let raw_info = raw_bridge_info(name)?;
    let raw_links = raw_link_info(name)?;
    let links = links(&raw_links);
    let props = props(&raw_info)?;

    Ok(Some(BridgeState { links, props }))
}

impl BridgeRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let current_state = query(&self.name)?;
        plan::reconcile(self.plan(current_state.as_ref()), opts)
    }

    fn plan(&self, current: Option<&BridgeState>) -> Plan {
        match current {
            Some(s) => {
                let steps = if s.links.is_empty() {
                    vec![self.remove_bridge_step()]
                } else {
                    vec![self.flush_link_step(&s.links), self.remove_bridge_step()]
                };

                Plan::change(format!("{}: remove", self.name), steps)
            }
            None => Plan::unchanged(format!("{}: does not exist", self.name)),
        }
    }

    fn flush_link_step(&self, links: &BTreeSet<LinkName>) -> Step {
        // We have to remove any links attached to the bridge before we can delete it
        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg("remove-bridge");

        for l in links {
            cmd.args(["-l", &l.to_string()]);
        }

        cmd.arg(&self.name);
        Step::new(format!("{}: detaching links", self.name), cmd)
    }

    fn remove_bridge_step(&self) -> Step {
        Step::new(
            format!("{}: deleting", self.name),
            cmd!(DLADM_BIN, "delete-bridge", &self.name.to_string()),
        )
    }
}

fn exists(bridge: &BridgeName) -> bool {
    cmd_success!(
        DLADM_BIN,
        "show-bridge",
        "-po",
        "bridge",
        bridge.to_string()
    )
}

fn raw_bridge_info(name: &BridgeName) -> anyhow::Result<String> {
    cmd_output!(
        DLADM_BIN,
        "show-bridge",
        "-po",
        "protect,priority,bhellotime,bfwddelay,forceproto,bmaxage",
        name
    )
}

fn props(raw_bridge_info: &str) -> anyhow::Result<BridgeProps> {
    let chunks: Vec<_> = raw_bridge_info.split(":").collect();

    ensure!(
        chunks.len() == 6,
        "cannot parse bridge state: {}",
        raw_bridge_info
    );

    Ok(BridgeProps {
        protect: chunks[0].to_owned(),
        priority: chunks[1]
            .parse::<u16>()
            .with_context(|| format!("invalid priority: {}", chunks[1]))?,
        hello_time: chunks[2]
            .parse::<u8>()
            .with_context(|| format!("invalid hello_time: {}", chunks[2]))?,
        forward_delay: chunks[3]
            .parse::<u8>()
            .with_context(|| format!("invalid forward_delay: {}", chunks[3]))?,
        force_protocol: chunks[4]
            .parse::<u8>()
            .with_context(|| format!("invalid force_protocol: {}", chunks[4]))?,
        max_age: chunks[5]
            .parse::<u8>()
            .with_context(|| format!("invalid max_age: {}", chunks[5]))?,
    })
}

fn raw_link_info(name: &BridgeName) -> anyhow::Result<String> {
    cmd_output!(DLADM_BIN, "show-bridge", "-lpo", "link", name)
}

fn links(raw_link_info: &str) -> BTreeSet<LinkName> {
    raw_link_info
        .lines()
        .filter_map(|l| LinkName::new(l).ok())
        .collect()
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::util::spec_helper::{Canned, DoerTest, DoerTestInput, assert_actions};

    const BRIDGE_EXISTS: &str = "/usr/sbin/dladm show-bridge -po bridge example";

    #[test]
    fn ensure_when_basic_bridge_does_not_exist() {
        assert_actions::<BridgeEnsure>(DoerTest {
            config: DoerTestInput::Example("bridge/ensure-basic-bridge.janet"),
            query_cmds: &[Canned::Fail(BRIDGE_EXISTS)],
            logged: &["example: must create"],
            cmds_run: &[
                "/usr/sbin/dladm create-bridge -P stp -p 32768 -m 20 -h 2 -d 15 -f 3 example",
            ],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_bridge_with_links_and_props_does_not_exist() {
        assert_actions::<BridgeEnsure>(DoerTest {
            config: DoerTestInput::Example("bridge/ensure-bridge-with-links-and-props.janet"),
            query_cmds: &[Canned::Fail(BRIDGE_EXISTS)],
            logged: &["example: must create"],
            cmds_run: &[
                "/usr/sbin/dladm create-bridge -P stp -p 4096 -m 27 -h 2 -d 15 -f 3 -l stub1 -l stub2 example",
            ],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_bridge_with_links_and_props_exists_and_is_correct() {
        assert_actions::<BridgeEnsure>(DoerTest {
            config: DoerTestInput::Example("bridge/ensure-bridge-with-links-and-props.janet"),
            query_cmds: &[
                Canned::Out(BRIDGE_EXISTS, "example"),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -po protect,priority,bhellotime,bfwddelay,forceproto,bmaxage example",
                    "stp:4096:2:15:3:27",
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -lpo link example",
                    "stub1\nstub2",
                ),
            ],
            logged: &["example: correct"],
            cmds_run: &[],
            change_made: false,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_bridge_with_links_and_props_exists_but_props_are_wrong() {
        assert_actions::<BridgeEnsure>(DoerTest {
            config: DoerTestInput::Example("bridge/ensure-bridge-with-links-and-props.janet"),
            query_cmds: &[
                Canned::Out(BRIDGE_EXISTS, "example"),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -po protect,priority,bhellotime,bfwddelay,forceproto,bmaxage example",
                    "stp:8192:2:25:6:27",
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -lpo link example",
                    "stub1\nstub2",
                ),
            ],
            logged: &[
                "example: modify",
                "example: modifying (priority: 8192 -> 4096, forward_delay: 25 -> 15, force_protocol: 6 -> 3)",
            ],
            cmds_run: &["/usr/sbin/dladm modify-bridge -p 4096 -d 15 -f 3 example"],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn ensure_when_bridge_with_links_and_props_exists_but_links_and_priority_are_wrong() {
        assert_actions::<BridgeEnsure>(DoerTest {
            config: DoerTestInput::Example("bridge/ensure-bridge-with-links-and-props.janet"),
            query_cmds: &[
                Canned::Out(
                    BRIDGE_EXISTS,
                    r#"example:stp:4096/0\:0\:0\:0\:0\:0:4096:4096/0\:0\:0\:0\:0\:0"#,
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -po protect,priority,bhellotime,bfwddelay,forceproto,bmaxage example",
                    "stp:1024:2:15:3:27",
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -lpo link example",
                    "stub1\nstub3",
                ),
            ],
            logged: &[
                "example: modify",
                "example: modifying (priority: 1024 -> 4096)",
                "example: add bridge links (stub2)",
                "example: remove bridge links (stub3)",
            ],
            cmds_run: &[
                "/usr/sbin/dladm modify-bridge -p 4096 example",
                "/usr/sbin/dladm add-bridge -l stub2 example",
                "/usr/sbin/dladm remove-bridge -l stub3 example",
            ],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn remove_when_bridge_does_not_exist() {
        assert_actions::<BridgeRemove>(DoerTest {
            config: DoerTestInput::Example("bridge/remove-bridge.janet"),
            query_cmds: &[Canned::Fail(BRIDGE_EXISTS)],
            logged: &["example: does not exist"],
            cmds_run: &[],
            change_made: false,
            noop: false,
        });
    }

    #[test]
    fn remove_when_bridge_exists_and_has_no_links() {
        assert_actions::<BridgeRemove>(DoerTest {
            config: DoerTestInput::Example("bridge/remove-bridge.janet"),
            query_cmds: &[
                Canned::Out(BRIDGE_EXISTS, "example"),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -po protect,priority,bhellotime,bfwddelay,forceproto,bmaxage example",
                    "stp:4096:2:15:3:27",
                ),
                Canned::Out("/usr/sbin/dladm show-bridge -lpo link example", ""),
            ],
            logged: &["example: remove", "example: deleting"],
            cmds_run: &["/usr/sbin/dladm delete-bridge example"],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn remove_when_bridge_exists_and_has_links() {
        assert_actions::<BridgeRemove>(DoerTest {
            config: DoerTestInput::Example("bridge/remove-bridge.janet"),
            query_cmds: &[
                Canned::Out(BRIDGE_EXISTS, "example"),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -po protect,priority,bhellotime,bfwddelay,forceproto,bmaxage example",
                    "stp:4096:2:15:3:27",
                ),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -lpo link example",
                    "stub1\nstub2",
                ),
            ],
            logged: &[
                "example: remove",
                "example: detaching links",
                "example: deleting",
            ],
            cmds_run: &[
                "/usr/sbin/dladm remove-bridge -l stub1 -l stub2 example",
                "/usr/sbin/dladm delete-bridge example",
            ],
            change_made: true,
            noop: false,
        });
    }

    #[test]
    fn remove_when_bridge_exists_noop() {
        assert_actions::<BridgeRemove>(DoerTest {
            config: DoerTestInput::Example("bridge/remove-bridge.janet"),
            query_cmds: &[
                Canned::Out(BRIDGE_EXISTS, "example"),
                Canned::Out(
                    "/usr/sbin/dladm show-bridge -po protect,priority,bhellotime,bfwddelay,forceproto,bmaxage example",
                    "stp:4096:2:15:3:27",
                ),
                Canned::Out("/usr/sbin/dladm show-bridge -lpo link example", ""),
            ],
            logged: &["example: remove", "example: deleting [noop]"],
            cmds_run: &[],
            change_made: true,
            noop: true,
        });
    }

    #[test]
    fn props_are_extracted_correctly() {
        assert_eq!(
            BridgeProps {
                protect: "stp".to_owned(),
                priority: 4096,
                hello_time: 2,
                forward_delay: 16,
                force_protocol: 3,
                max_age: 20,
            },
            props("stp:4096:2:16:3:20").unwrap()
        );

        assert_eq!(
            BridgeProps {
                protect: "stp".to_owned(),
                priority: 32768,
                hello_time: 2,
                forward_delay: 15,
                force_protocol: 3,
                max_age: 20,
            },
            props("stp:32768:2:15:3:20").unwrap()
        );
    }

    #[test]
    fn links_are_extracted_correctly() {
        assert_eq!(BTreeSet::new(), links(""));

        assert_eq!(
            BTreeSet::from([
                LinkName::new("stub0").unwrap(),
                LinkName::new("stub2").unwrap(),
            ]),
            links("stub0\nstub2")
        );
    }
}
