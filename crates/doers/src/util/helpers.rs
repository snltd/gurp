use anyhow::Context;
use camino::Utf8Path;
use nix::sys::stat;
use os_types::FileMode;
use serde::Deserialize;
use util::file::NameOrId;
use util::users_and_groups;

#[derive(Deserialize, Debug)]
#[cfg_attr(test, derive(PartialEq))]
pub struct Metadata {
    pub group: NameOrId,
    pub mode: FileMode,
    pub owner: NameOrId,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Perms {
    pub mode: u32,
    pub owner: u32,
    pub group: u32,
}

impl Metadata {
    pub(crate) fn resolved(&self) -> anyhow::Result<Perms> {
        Ok(Perms {
            mode: self.mode.as_u32(),
            group: users_and_groups::group_from(&self.group)?.as_raw(),
            owner: users_and_groups::owner_from(&self.owner)?.as_raw(),
        })
    }
}

pub(crate) fn current_perms(path: &Utf8Path) -> anyhow::Result<Perms> {
    let stat_md = stat::stat(path.as_std_path())
        .with_context(|| format!("current_perms() failed to stat {path}"))?;

    Ok(Perms {
        owner: stat_md.st_uid,
        group: stat_md.st_gid,
        mode: stat_md.st_mode & 0o7777,
    })
}
