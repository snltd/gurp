use anyhow::{Context, ensure};
use bytesize::ByteSize;
use camino::Utf8PathBuf;
use common::cmd;
use common::constants::{ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE, ZFS_BIN, ZFS_LX_BIN};
use common::types::{ApplyOpts, ApplySummary};
use os_types::GurpId;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use util::checksum::Checksum;
use util::deserializer::property_deserializer;
use util::file::{self, FromSource};

static ZFS_BIN_PATH: LazyLock<&'static str> = LazyLock::new(zfs_bin);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(PartialEq))]
pub struct ZfsEnsure {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: String,
    pub size: Option<String>,
    #[serde(default, deserialize_with = "property_deserializer")]
    pub properties: ZfsProperties,
    pub checksum: Option<Checksum>,
    pub create_from: Option<String>,
}

type ZfsProperties = HashMap<String, String>;

#[derive(Debug, Deserialize)]
#[cfg_attr(test, derive(PartialEq))]
pub struct ZfsRemove {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: String,
}

impl ZfsEnsure {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let fs = &self.name;
        if !zfs_exists(fs)? {
            if self.create_from.is_some() {
                self.create_filesystem_from_snapshot(opts)
            } else {
                self.create_filesystem(opts)
            }
        } else {
            tracing::debug!("zfs: {fs} exists");
            let current_state = zfs_state(fs)?;
            let mut run_cmd = false;
            let mut cmd = Command::new(*ZFS_BIN_PATH);
            cmd.arg("set");

            for (property, desired_value) in &self.properties {
                if let Some(current_value) = current_state.get(property) {
                    if current_value == desired_value || compare_bytes(current_value, desired_value)
                    {
                        tracing::debug!("{}: already {}", property, desired_value);
                    } else {
                        tracing::info!(
                            "change zfs {}: [{}] {} -> {}",
                            property,
                            fs,
                            current_value,
                            desired_value,
                        );
                        run_cmd = true;
                        cmd.arg(format!("{property}={desired_value}"));
                    }
                }
            }

            if run_cmd {
                cmd.arg(fs);
                tracing::debug!(command = cmd::to_string(&cmd));

                if !opts.noop {
                    run_cmd!(&mut cmd)
                        .with_context(|| format!("failed to modify ZFS filesystem {fs}"))?;
                }

                Ok(ONE_RESOURCE_ONE_CHANGE)
            } else {
                tracing::debug!("no change: {fs}");
                Ok(ONE_RESOURCE_NO_CHANGE)
            }
        }
    }

    fn create_filesystem(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        tracing::info!("creating filesystem: {}", self.name);

        let mut cmd = Command::new(*ZFS_BIN_PATH);
        cmd.arg("create");

        for (property, value) in &self.properties {
            cmd.arg("-o");
            cmd.arg(format!("{property}={value}"));
        }

        if let Some(size) = &self.size {
            cmd.arg("-V");
            cmd.arg(size);
        }

        if opts.noop {
            cmd.arg("-n");
        }

        cmd.arg(&self.name).stderr(Stdio::piped());
        tracing::debug!(command = cmd::to_string(&cmd));

        if !opts.noop {
            run_cmd!(&mut cmd)
                .with_context(|| format!("failed to create ZFS filesystem {}", self.name))?;
        }

        Ok(ONE_RESOURCE_ONE_CHANGE)
    }

    fn create_filesystem_from_snapshot(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        tracing::info!("creating filesystem: {} from snapshot", self.name);

        let from_source = self.create_from.as_deref().context("no create-from")?;
        let archive = FromSource::try_from(from_source)?;

        let archive_path = file::local_or_remote(&archive, self.checksum.as_ref(), opts)?;
        let handle = File::open(archive_path.path())?;

        let mut cmd = Command::new(*ZFS_BIN_PATH);
        cmd.arg("recv");

        for (property, value) in &self.properties {
            cmd.arg("-o");
            cmd.arg(format!("{property}={value}"));
        }

        if opts.noop {
            cmd.arg("-n");
        }

        cmd.arg(&self.name);
        cmd.stdin(Stdio::from(handle));

        let mut child = cmd.spawn()?;
        let status = child.wait().context("error running zfs recv")?;

        ensure!(
            status.success(),
            "failed to crate {} from ZFS snapshot",
            self.name
        );

        Ok(ONE_RESOURCE_ONE_CHANGE)
    }
}

impl ZfsRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        tracing::debug!("zfs: looking for {}", self.name);

        if zfs_exists(&self.name)? {
            tracing::info!("removing filesystem: {}", self.name);
            remove_filesystem(&self.name, opts)
        } else {
            tracing::debug!("not present: {}", self.name);
            Ok(ONE_RESOURCE_NO_CHANGE)
        }
    }
}

pub fn remove_filesystem(name: &str, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
    cmd_change_or_noop!(opts, *ZFS_BIN_PATH, "destroy", "-r", name)
        .with_context(|| format!("failed to destroy ZFS filesystem {}", name))
}

fn zfs_bin() -> &'static str {
    if Utf8PathBuf::from(ZFS_BIN).exists() {
        ZFS_BIN
    } else if Utf8PathBuf::from(ZFS_LX_BIN).exists() {
        ZFS_LX_BIN
    } else {
        panic!("No ZFS binary");
    }
}

fn zfs_state(name: &str) -> anyhow::Result<ZfsProperties> {
    let mut ret = HashMap::new();
    let prop_vals = cmd_output!(*ZFS_BIN_PATH, "get", "-pHo", "property,value", "all", name)
        .with_context(|| format!("failed to get ZFS properties for {name}"))?;

    for l in prop_vals.lines() {
        let bits: Vec<_> = l.split_whitespace().collect();

        if bits.len() != 2 {
            continue;
        }

        ret.insert(bits[0].to_owned(), bits[1].to_owned());
    }

    Ok(ret)
}

pub fn zfs_exists(name: &str) -> anyhow::Result<bool> {
    cmd_success!(*ZFS_BIN_PATH, "list", "-Ho", "name", name)
}

// zfs get -p returns sizes as bytes; our user may have specified bytes or used a suffix
fn compare_bytes(current_value: &str, desired_value: &str) -> bool {
    if desired_value.ends_with(['M', 'G', 'k', 'E'])
        && let Ok(parsed_desired) = format!("{desired_value}iB").parse::<ByteSize>()
    {
        parsed_desired.as_u64().to_string() == *current_value
    } else {
        current_value == desired_value
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use tester::{deserialized_example, propmap};

    #[test]
    fn test_deserialize_zfs_ensure_filesystem_with_properties() {
        assert_eq!(
            ZfsEnsure {
                id: GurpId::new("/NO-ROLE/zfs/zfs-example-1").unwrap(),
                name: "rpool/example/filesystem".to_owned(),
                size: None,
                properties: propmap! {
                    "compression" => "gzip-9",
                    "dedup" => "on",
                    "mountpoint" => "/example/mountpoint",
                    "devices" => "off",
                },
                create_from: None,
                checksum: None,
            },
            deserialized_example("zfs/ensure-filesystem-with-properties.janet")
        );
    }

    #[test]
    fn test_deserialize_zfs_ensure_volume_with_label() {
        assert_eq!(
            ZfsEnsure {
                id: GurpId::new("/NO-ROLE/zfs/example-zfs-vol").unwrap(),
                name: "rpool/example/volume".to_owned(),
                size: Some("10G".to_owned()),
                properties: propmap! {},
                create_from: None,
                checksum: None,
            },
            deserialized_example("zfs/ensure-volume-with-label.janet")
        );
    }

    #[test]
    fn test_deserialize_zfs_remove_dataset() {
        assert_eq!(
            ZfsRemove {
                id: GurpId::new("/NO-ROLE/zfs/rpool_old_filesystem").unwrap(),
                name: "rpool/old/filesystem".to_owned(),
            },
            deserialized_example("zfs/remove-dataset.janet")
        );
    }

    #[test]
    fn test_compare_bytes() {
        assert!(compare_bytes("10", "10"));
        assert!(compare_bytes("1024", "1k"));
        assert!(compare_bytes("1048576", "1M"));
        assert!(compare_bytes("10737418240", "10G"));
    }
}
