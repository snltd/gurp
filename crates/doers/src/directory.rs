use crate::util::helpers::Perms;
use crate::util::helpers::{self, Metadata};
use crate::util::plan::{self, PermPlan};
use crate::util::{Action, Plan, Step, act};
use anyhow::{Context, bail, ensure};
use camino::{Utf8Path, Utf8PathBuf};
use common::constants::PROTECTED_DIRS;
use common::types::{ApplyOpts, ApplySummary};
use os_types::GurpId;
use serde::Deserialize;
use util::checksum::Checksum;

#[derive(Deserialize, Debug)]
#[cfg_attr(test, derive(PartialEq))]
#[serde(rename_all = "kebab-case")]
pub struct DirectoryEnsure {
    #[serde(rename = "_id")]
    pub id: GurpId,
    #[serde(rename = "name")]
    pub path: Utf8PathBuf,
    #[serde(flatten)]
    pub props: Metadata,
    pub checksum: Option<Checksum>,
    pub create_from: Option<String>,
    pub create_with: Option<String>,
}

#[derive(Deserialize, Debug)]
#[cfg_attr(test, derive(PartialEq))]
pub struct DirectoryRemove {
    #[serde(rename = "_id")]
    pub id: GurpId,
    #[serde(rename = "name")]
    pub path: Utf8PathBuf,
}

impl DirectoryEnsure {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        if self.create_from.is_some() && self.create_with.is_some() {
            bail!("at most of create-from and create-with is allowed");
        }

        let current_state = self.query()?;

        let path_parent = if self.create_from.is_some() {
            Some(
                self.path
                    .parent()
                    .with_context(|| format!("cannot get parent of {}", self.path))?,
            )
        } else {
            None
        };

        act::reconcile(self.plan(&current_state, path_parent), opts)
    }

    fn query(&self) -> anyhow::Result<PermPlan> {
        let desired_perms = self.props.resolved()?;

        if self.path.exists() {
            ensure!(
                self.path.is_dir(),
                "{} exists and is not a directory",
                self.path
            );

            Ok(PermPlan {
                current: Some(helpers::current_perms(&self.path)?),
                desired: desired_perms,
            })
        } else {
            Ok(PermPlan {
                current: None,
                desired: desired_perms,
            })
        }
    }

    fn plan(&self, perms: &PermPlan, parent: Option<&Utf8Path>) -> Plan {
        if let Some(current) = &perms.current {
            // A directory exists
            if *current == perms.desired {
                Plan::unchanged(format!("{}: correct", self.path))
            } else {
                plan::plan_perms(&self.path, perms)
            }
        } else {
            // No directory exists
            if let Some(archive) = &self.create_from {
                Plan::change(
                    format!("{}: create from archive {archive}", self.path),
                    vec![
                        self.archive_step(parent.expect("archive is unset"), archive),
                        self.owner_step(&perms.desired),
                        self.mode_step(perms.desired.mode),
                    ],
                )
            } else if let Some(archive) = &self.create_with {
                Plan::change(
                    format!("{}: create with archive {archive}", self.path),
                    vec![
                        self.mkdir_step(),
                        self.archive_step(&self.path, archive),
                        self.owner_step(&perms.desired),
                        self.mode_step(perms.desired.mode),
                    ],
                )
            } else {
                Plan::change(
                    format!("{}: create", self.path),
                    vec![
                        self.mkdir_step(),
                        self.owner_step(&perms.desired),
                        self.mode_step(perms.desired.mode),
                    ],
                )
            }
        }
    }

    fn archive_step(&self, target_dir: &Utf8Path, archive: &str) -> Step {
        Step::new(
            format!("{}: unpack archive: {archive} in {target_dir}", self.path),
            Action::UnpackArchive {
                target_dir: target_dir.to_owned(),
                archive: archive.to_owned(),
                checksum: self.checksum.clone(),
            },
            None,
        )
    }

    fn mkdir_step(&self) -> Step {
        Step::new(
            format!("{}: create directory", self.path),
            Action::CreateDir(self.path.clone()),
            None,
        )
    }

    fn mode_step(&self, mode: u32) -> Step {
        Step::new(
            format!("{}: set mode to {mode:04o}", self.path),
            Action::SetMode {
                path: self.path.clone(),
                mode,
            },
            None,
        )
    }

    fn owner_step(&self, desired: &Perms) -> Step {
        Step::new(
            format!("{}: set ownership", self.path),
            Action::SetOwnerAndGroup {
                path: self.path.clone(),
                owner: desired.owner,
                group: desired.group,
            },
            None,
        )
    }
}

impl DirectoryRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        ensure!(
            !PROTECTED_DIRS.contains(&self.path),
            format!("{}: protected resource", self.path)
        );

        let exists = self.path.exists();

        if exists && !self.path.is_dir() {
            bail!("{}: is not a directory", self.path);
        }

        act::reconcile(self.plan(exists), opts)
    }

    fn plan(&self, exists: bool) -> Plan {
        if exists {
            Plan::change(
                format!("{}: remove", self.path),
                vec![Step::new(
                    format!("{}: removing", self.path),
                    Action::RemoveDir(self.path.to_owned()),
                    None,
                )],
            )
        } else {
            Plan::unchanged(format!("{}: does not exist", self.path))
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use camino_tempfile_ext::prelude::*;
    use common::constants::{ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE};
    use indoc::formatdoc;
    use os_types::FileMode;
    use pretty_assertions::assert_eq;
    use snltest::fixture;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use tester::{deserialized_example, janet2json, my_group, my_user};
    use tracing_test::traced_test;
    use util::file::NameOrId;

    #[test]
    fn test_deserialize_ensure_directory_defaults() {
        assert_eq!(
            DirectoryEnsure {
                path: Utf8PathBuf::from("/example/dir_1"),
                id: GurpId::new("/NO-ROLE/directory/_example_dir_1").unwrap(),
                create_from: None,
                create_with: None,
                checksum: None,
                props: Metadata {
                    owner: NameOrId::Name("root".to_owned()),
                    group: NameOrId::Name("root".to_owned()),
                    mode: FileMode::new("755").unwrap(),
                }
            },
            deserialized_example("directory/ensure-default-dir.janet")
        );
    }

    #[test]
    fn test_deserialize_ensure_directory_with_ids() {
        assert_eq!(
            DirectoryEnsure {
                path: Utf8PathBuf::from("/example/dir_3"),
                id: GurpId::new("/NO-ROLE/directory/my-dir").unwrap(),
                create_from: None,
                create_with: None,
                checksum: None,
                props: Metadata {
                    owner: NameOrId::Id(4),
                    group: NameOrId::Id(12),
                    mode: FileMode::new("2750").unwrap(),
                }
            },
            deserialized_example("directory/ensure-with-ids.janet")
        );
    }

    #[test]
    fn test_deserialize_ensure_directory_with_names() {
        assert_eq!(
            DirectoryEnsure {
                path: Utf8PathBuf::from("/example/dir_2"),
                id: GurpId::new("/NO-ROLE/directory/all-the-specs").unwrap(),
                create_from: None,
                create_with: None,
                checksum: None,
                props: Metadata {
                    owner: NameOrId::Name("adm".to_owned()),
                    group: NameOrId::Name("sys".to_owned()),
                    mode: FileMode::new("0700").unwrap(),
                }
            },
            deserialized_example("directory/ensure-with-names.janet")
        );
    }

    #[test]
    fn test_deserialize_remove_directory() {
        assert_eq!(
            DirectoryRemove {
                id: GurpId::new("/NO-ROLE/directory/_example").unwrap(),
                path: Utf8PathBuf::from("/example"),
            },
            deserialized_example("directory/remove-dir.janet")
        );
    }

    #[test]
    fn test_directory_ensure_apply_noop() {
        let temp_dir = Utf8TempDir::new().unwrap();
        let dir = temp_dir.child("test_directory");
        let json_def = janet2json(&format!("(directory/ensure \"{}\")", dir.as_path()));
        let sut: DirectoryEnsure = serde_json::from_str(&json_def).unwrap();

        assert!(!dir.exists());
        assert_eq!(
            ONE_RESOURCE_ONE_CHANGE,
            sut.apply(&ApplyOpts {
                noop: true,
                ..Default::default()
            })
            .unwrap()
        );
        assert!(!dir.exists());
    }

    #[test]
    #[traced_test]
    fn test_directory_ensure_already_exists() {
        let temp_dir = Utf8TempDir::new().unwrap();
        let dir = temp_dir.child("test_directory");
        dir.create_dir_all().unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o0750)).unwrap();

        assert!(dir.exists());

        let json_def = janet2json(&formatdoc! { r#"
            (directory/ensure "{}"
                :mode "0750"
                :owner "{}"
                :group "{}")
            "#,
            dir.as_path(),
            my_user(),
            my_group(),
        });

        let sut: DirectoryEnsure = serde_json::from_str(&json_def).unwrap();

        assert_eq!(
            ONE_RESOURCE_NO_CHANGE,
            sut.apply(&ApplyOpts::default()).unwrap()
        );
        assert!(dir.exists());
        assert!(
            logs_contain("test_directory: correct"),
            "logs did not contain success message",
        );
    }

    #[test]
    fn test_directory_ensure_change_mode() {
        let temp_dir = Utf8TempDir::new().unwrap();
        let dir = temp_dir.child("test_directory");
        dir.create_dir_all().unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o0750)).unwrap();

        assert!(dir.exists());

        let json_def = janet2json(&formatdoc! { r#"
            (directory/ensure "{}"
                :mode "0775"
                :owner "{}"
                :group "{}")
            "#,
            &dir.as_path(),
            my_user(),
            my_group(),
        });

        let sut: DirectoryEnsure = serde_json::from_str(&json_def).unwrap();

        assert_eq!(
            ONE_RESOURCE_ONE_CHANGE,
            sut.apply(&ApplyOpts::default()).unwrap()
        );
        assert!(dir.exists());

        let metadata = fs::metadata(&dir).unwrap();

        assert_eq!(metadata.permissions().mode() & 0o7777, 0o0775);
    }

    #[test]
    fn test_directory_remove_apply_does_not_exist() {
        let json_def = janet2json(r#"(directory/remove "/no/such/dir")"#);
        let sut: DirectoryRemove = serde_json::from_str(&json_def).unwrap();
        assert_eq!(
            ONE_RESOURCE_NO_CHANGE,
            sut.apply(&ApplyOpts::default()).unwrap()
        );
    }

    #[test]
    fn test_directory_remove_apply_not_allowed() {
        let json_def = janet2json(r#"(directory/remove "/usr")"#);
        let sut: DirectoryRemove = serde_json::from_str(&json_def).unwrap();
        assert!(sut.apply(&ApplyOpts::default()).is_err());
    }

    #[test]
    fn test_directory_remove_apply_works() {
        let temp = Utf8TempDir::new().unwrap();
        let dir = temp.child("test_directory");
        dir.create_dir_all().unwrap();

        let json_def = janet2json(&format!("(directory/remove \"{}\")", dir.as_path()));
        let sut: DirectoryRemove = serde_json::from_str(&json_def).unwrap();

        assert!(dir.exists());
        assert_eq!(
            ONE_RESOURCE_ONE_CHANGE,
            sut.apply(&ApplyOpts::default()).unwrap()
        );
        assert!(!dir.exists());
    }

    #[test]
    fn test_directory_remove_apply_noop() {
        let temp_dir = Utf8TempDir::new().unwrap();
        let dir = temp_dir.child("test_directory");
        dir.create_dir_all().unwrap();

        let json_def = janet2json(&format!("(directory/remove \"{}\")", dir.as_path()));
        let sut: DirectoryRemove = serde_json::from_str(&json_def).unwrap();

        assert!(dir.exists());
        assert_eq!(
            ONE_RESOURCE_ONE_CHANGE,
            sut.apply(&ApplyOpts {
                noop: true,
                ..Default::default()
            })
            .unwrap()
        );
        assert!(dir.exists());
    }

    #[test]
    fn test_directory_create_with_remote_archive_with_checksum() {
        let temp_dir = Utf8TempDir::new().unwrap();
        let dir = temp_dir.child("test_directory");

        assert!(!dir.exists());

        let json_def = janet2json(&formatdoc! { r#"
            (directory/ensure "{}"
                :mode "0700"
                :owner "{}"
                :group "{}"
                :create-with "https://github.com/snltd/gurp/releases/download/v2.5.0/gurp-v2.5.0-omnios.tar.gz"
                (file/checksum
                    :algorithm "sha256"
                    :literal "402a8a3d0054ddb12eff3a2ff35269722f9555b4666d2ce1d69a08bab774a2df"))"#,
            &dir.as_path(),
            my_user(),
            my_group(),
        });

        let sut: DirectoryEnsure = serde_json::from_str(&json_def).unwrap();

        assert_eq!(
            ONE_RESOURCE_ONE_CHANGE,
            sut.apply(&ApplyOpts {
                gurp_dir_tmp: Some(Utf8PathBuf::from("/tmp")),
                ..Default::default()
            })
            .unwrap()
        );

        assert!(dir.exists());
        assert!(dir.join("gurp").exists());
        let metadata = fs::metadata(&dir).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o7777, 0o0700);
    }

    #[test]
    fn test_directory_create_from_local_archive_without_checksum() {
        let temp_dir = Utf8TempDir::new().unwrap();
        let dir = temp_dir.child("sample");

        assert!(!dir.exists());

        let json_def = janet2json(&formatdoc! { r#"
                (directory/ensure "{}"
                    :mode "0750"
                    :owner "{}"
                    :group "{}"
                    :create-from "{}")"#,
            &dir.as_path(),
            my_user(),
            my_group(),
            fixture!("directory/sample.tar")
        });

        let sut: DirectoryEnsure = serde_json::from_str(&json_def).unwrap();

        assert_eq!(
            ONE_RESOURCE_ONE_CHANGE,
            sut.apply(&ApplyOpts::default()).unwrap()
        );

        assert!(dir.exists());
        assert!(dir.join("sample_file").exists());
        let metadata = fs::metadata(&dir).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o7777, 0o0750);
    }
}
