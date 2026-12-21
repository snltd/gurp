use anyhow::{Context, bail, ensure};
use common::cmd;
use common::constants::{DLADM_BIN, ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE};
use common::types::{ApplyOpts, ApplySummary};
use os_types::{BridgeName, GurpId, LinkName};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fmt::Debug;
use std::process::Command;

#[derive(Deserialize, Debug)]
#[cfg_attr(test, derive(PartialEq))]
#[serde(rename_all = "kebab-case")]
pub struct BridgeEnsure {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: BridgeName,
    #[serde(flatten)]
    pub desired_state: BridgeState,
}

struct RawBridgeState {
    state: String,
    links: String,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub struct BridgeState {
    pub links: Option<BTreeSet<LinkName>>,
    pub protect: String,
    pub priority: u16,
    pub max_age: u8,
    pub hello_time: u8,
    pub forward_delay: u8,
    pub force_protocol: u8,
}

#[derive(Deserialize, Debug, PartialEq)]
pub struct BridgeRemove {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: BridgeName,
}

impl BridgeEnsure {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        if bridge_exists(&self.name)? {
            let current_state = parse_bridge(&describe_bridge(&self.name)?)?;

            if current_state == self.desired_state {
                tracing::debug!("state of bridge {} is correct", self.name);
                Ok(ONE_RESOURCE_NO_CHANGE)
            } else {
                self.align_state(&current_state, opts)
            }
        } else {
            tracing::info!("creating bridge {}", self.name);
            self.create_bridge(opts)
        }
    }

    fn create_bridge(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let mut cmd = Command::new(DLADM_BIN);
        cmd.arg("create-bridge");
        cmd.args(["-P", &self.desired_state.protect]);
        cmd.args(["-p", &self.desired_state.priority.to_string()]);
        cmd.args(["-m", &self.desired_state.max_age.to_string()]);
        cmd.args(["-h", &self.desired_state.hello_time.to_string()]);
        cmd.args(["-d", &self.desired_state.forward_delay.to_string()]);
        cmd.args(["-f", &self.desired_state.force_protocol.to_string()]);

        if let Some(links) = &self.desired_state.links {
            for link in links {
                cmd.args(["-l", &link.to_string()]);
            }
        }

        cmd.arg(&self.name);
        tracing::debug!(command = cmd::to_string(&cmd));

        if !opts.noop {
            run_cmd!(&mut cmd).with_context(|| format!("failed to create bridge {}", self.name))?;
        }

        Ok(ONE_RESOURCE_ONE_CHANGE)
    }

    fn flag_up<T: std::fmt::Display>(&self, thing: &str, from: T, to: T) {
        tracing::info!(
            "bridge {}: changing {}: {} -> {}",
            self.name,
            thing,
            from,
            to
        );
    }

    fn align_properties(&self, current: &BridgeState, opts: &ApplyOpts) -> anyhow::Result<bool> {
        let desired = &self.desired_state;
        let mut change = false;
        let mut cmd = Command::new(DLADM_BIN);

        cmd.arg("modify-bridge");

        if current.protect != desired.protect {
            self.flag_up("protect", &current.protect, &desired.protect);
            cmd.args(["-P", &desired.protect]);
            change = true;
        }

        if current.priority != desired.priority {
            self.flag_up("priority", current.priority, desired.priority);
            cmd.args(["-p", &desired.priority.to_string()]);
            change = true;
        }

        if current.max_age != desired.max_age {
            self.flag_up("max_age", current.max_age, desired.max_age);
            cmd.args(["-m", &desired.max_age.to_string()]);
            change = true;
        }

        if current.hello_time != desired.hello_time {
            self.flag_up("hello_time", current.hello_time, desired.hello_time);
            cmd.args(["-h", &desired.hello_time.to_string()]);
            change = true;
        }

        if current.forward_delay != desired.forward_delay {
            self.flag_up(
                "forward_delay",
                current.forward_delay,
                desired.forward_delay,
            );
            cmd.args(["-d", &desired.forward_delay.to_string()]);
            change = true;
        }

        if current.force_protocol != desired.force_protocol {
            self.flag_up(
                "force_protocol",
                current.force_protocol,
                desired.force_protocol,
            );
            cmd.args(["-f", &desired.force_protocol.to_string()]);
            change = true;
        }

        if change {
            cmd.arg(&self.name);
            tracing::debug!(command = cmd::to_string(&cmd));

            if !opts.noop {
                run_cmd!(&mut cmd)
                    .with_context(|| format!("failed to modify bridge {}", self.name))?;
            }
        }
        Ok(change)
    }

    fn align_state(&self, current: &BridgeState, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let no_links = BTreeSet::new();

        let mut change = align_links(
            &self.name,
            self.desired_state.links.as_ref().unwrap_or(&no_links),
            current.links.as_ref().unwrap_or(&no_links),
            opts,
        )?;

        if self.align_properties(current, opts)? {
            change = true;
        }

        if change {
            Ok(ONE_RESOURCE_ONE_CHANGE)
        } else {
            Ok(ONE_RESOURCE_NO_CHANGE)
        }
    }
}

impl BridgeRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        if bridge_exists(&self.name)? {
            tracing::info!("removing bridge {}", self.name);
            self.flush_links(opts)?;
            self.delete_bridge(opts)
        } else {
            tracing::debug!("bridge {} does not exist", self.name);
            Ok(ONE_RESOURCE_NO_CHANGE)
        }
    }

    // We have to remove any links attached to the bridge before we can delete it
    fn flush_links(&self, opts: &ApplyOpts) -> anyhow::Result<()> {
        let no_links = BTreeSet::new();

        let current_state = parse_bridge(&describe_bridge(&self.name)?)?;

        align_links(
            &self.name,
            &no_links,
            current_state.links.as_ref().unwrap_or(&no_links),
            opts,
        )?;

        Ok(())
    }

    fn delete_bridge(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let mut cmd = cmd!(DLADM_BIN, "delete-bridge", &self.name.to_string());

        if !opts.noop {
            run_cmd!(&mut cmd)
                .with_context(|| format!("failed to delete bridge: {}", self.name))?;
        }

        Ok(ONE_RESOURCE_ONE_CHANGE)
    }
}

fn modify_links(
    name: &BridgeName,
    action: &str,
    links: Vec<&LinkName>,
    opts: &ApplyOpts,
) -> anyhow::Result<()> {
    let mut message = match action {
        "add-bridge" => format!("Adding link(s) to bridge {}: ", name),
        "remove-bridge" => format!("Removing link(s) from bridge {}: ", name),
        _ => bail!("unknown modify-links action"),
    };

    let mut cmd = Command::new(DLADM_BIN);
    cmd.arg(action);

    for link in links {
        cmd.args(["-l", &link.to_string()]);
        message.push_str(&format!("{link} "));
    }

    cmd.arg(name);
    tracing::info!(message);
    tracing::debug!(command = cmd::to_string(&cmd));

    if !opts.noop {
        run_cmd!(&mut cmd).with_context(|| format!("failed to modify bridge {name}"))?;
    }

    Ok(())
}

fn describe_bridge(name: &BridgeName) -> anyhow::Result<RawBridgeState> {
    let state = cmd_output!(
        DLADM_BIN,
        "show-bridge",
        "-p",
        "-o",
        "protect,priority,bhellotime,bfwddelay,forceproto,bmaxage",
        name
    )
    .with_context(|| format!("failed to get state of bridge {name}"))?;

    let links = cmd_output!(DLADM_BIN, "show-bridge", "-l", "-p", "-o", "link", name)
        .with_context(|| format!("failed to find links for bridge {name}"))?;

    Ok(RawBridgeState { state, links })
}

fn align_links(
    bridge_name: &BridgeName,
    desired_links: &BTreeSet<LinkName>,
    current_links: &BTreeSet<LinkName>,
    opts: &ApplyOpts,
) -> anyhow::Result<bool> {
    let mut change = false;

    let add_links: Vec<_> = desired_links.difference(current_links).collect();
    let remove_links: Vec<_> = current_links.difference(desired_links).collect();

    if !add_links.is_empty() {
        modify_links(bridge_name, "add-bridge", add_links, opts)?;
        change = true;
    }

    if !remove_links.is_empty() {
        modify_links(bridge_name, "remove-bridge", remove_links, opts)?;
        change = true;
    }

    Ok(change)
}

fn parse_bridge(raw: &RawBridgeState) -> anyhow::Result<BridgeState> {
    let state_chunks: Vec<_> = raw.state.split(":").collect();

    ensure!(
        state_chunks.len() == 6,
        "cannot parse bridge state: {}",
        raw.state
    );

    let links = if raw.links.is_empty() {
        None
    } else {
        let lines = raw
            .links
            .lines()
            .map(LinkName::new)
            .collect::<anyhow::Result<BTreeSet<LinkName>>>()?;
        Some(lines)
    };

    Ok(BridgeState {
        protect: state_chunks[0].to_owned(),
        priority: state_chunks[1].parse::<u16>()?,
        hello_time: state_chunks[2].parse::<u8>()?,
        forward_delay: state_chunks[3].parse::<u8>()?,
        force_protocol: state_chunks[4].parse::<u8>()?,
        max_age: state_chunks[5].parse::<u8>()?,
        links,
    })
}

fn bridge_exists(bridge: &BridgeName) -> anyhow::Result<bool> {
    let raw = cmd_output!(DLADM_BIN, "show-bridge", "-p")
        .with_context(|| format!("failed to check if bridge {bridge} exists"))?;

    Ok(raw.lines().any(|l| l.starts_with(&format!("{bridge}:"))))
}

#[cfg(test)]
mod test {
    use super::*;
    use pretty_assertions::assert_eq;
    use tester::deserialized_example;

    #[test]
    fn test_deserialize_ensure_basic_bridge() {
        assert_eq!(
            BridgeEnsure {
                name: BridgeName::new("basic").unwrap(),
                id: GurpId::new("/NO-ROLE/bridge/basic").unwrap(),
                desired_state: BridgeState {
                    protect: "stp".to_owned(),
                    priority: 32768,
                    hello_time: 2,
                    forward_delay: 15,
                    force_protocol: 3,
                    max_age: 20,
                    links: None,
                },
            },
            deserialized_example("bridge/ensure-basic-bridge.janet")
        );
    }

    #[test]
    fn test_deserialize_ensure_bridge_with_links_and_props() {
        assert_eq!(
            BridgeEnsure {
                name: BridgeName::new("with_links").unwrap(),
                id: GurpId::new("/NO-ROLE/bridge/with_links").unwrap(),
                desired_state: BridgeState {
                    protect: "stp".to_owned(),
                    priority: 4096,
                    hello_time: 2,
                    forward_delay: 15,
                    force_protocol: 3,
                    max_age: 27,
                    links: Some(BTreeSet::from([
                        LinkName::new("stub1").unwrap(),
                        LinkName::new("stub2").unwrap(),
                    ]))
                },
            },
            deserialized_example("bridge/ensure-bridge-with-links-and-props.janet")
        );
    }

    #[test]
    fn test_deserialize_remove_bridge() {
        assert_eq!(
            BridgeRemove {
                name: BridgeName::new("unwanted").unwrap(),
                id: GurpId::new("/NO-ROLE/bridge/unwanted").unwrap(),
            },
            deserialized_example("bridge/remove-bridge.janet")
        );
    }

    #[test]
    fn test_parse_bridge() {
        assert_eq!(
            BridgeState {
                links: None,
                protect: "stp".to_owned(),
                priority: 4096,
                hello_time: 2,
                forward_delay: 16,
                force_protocol: 3,
                max_age: 20,
            },
            parse_bridge(&RawBridgeState {
                state: "stp:4096:2:16:3:20".to_owned(),
                links: String::new(),
            })
            .unwrap()
        );

        assert_eq!(
            BridgeState {
                protect: "stp".to_owned(),
                priority: 32768,
                hello_time: 2,
                forward_delay: 15,
                force_protocol: 3,
                max_age: 20,
                links: Some(BTreeSet::from([
                    LinkName::new("stub0").unwrap(),
                    LinkName::new("stub2").unwrap(),
                ]))
            },
            parse_bridge(&RawBridgeState {
                state: "stp:32768:2:15:3:20".to_owned(),
                links: "stub0\nstub2".to_owned(),
            })
            .unwrap()
        );
    }
}
