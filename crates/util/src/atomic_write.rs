use crate::file::{self, FileMetadata, NameOrId};
use anyhow::{Context, ensure};
use camino::Utf8Path;
use camino_tempfile::Builder;
use common::types::ApplyOpts;
use os_types::FileMode;
use std::fs::{self, File};
use std::time::{SystemTime, UNIX_EPOCH};

/// Everything that writes a file ends up here. It handles noops, backups, and creates the
/// desired content as a temp file before persisting it to the required path. Used by the
/// file doers, and super::http::remote_file_to_disk
pub fn install(
    path: &Utf8Path,
    backup_suffix: Option<&str>,
    opts: &ApplyOpts,
    write_fn: impl FnOnce(&mut File) -> anyhow::Result<()>,
) -> anyhow::Result<bool> {
    if opts.noop {
        return Ok(true);
    }

    let parent = path
        .parent()
        .with_context(|| format!("cannot determine parent directory of {path}"))?;

    let mut tmp = Builder::new()
        .prefix(".gurp-tmp-")
        .tempfile_in(parent)
        .with_context(|| format!("cannot create temp file in {parent}"))?;

    write_fn(tmp.as_file_mut())?;

    tmp.as_file()
        .sync_all()
        .with_context(|| format!("cannot sync {path}"))?;

    if let Some(suffix) = backup_suffix
        && path.exists()
    {
        back_up(path, suffix, false, opts).with_context(|| format!("cannot back up {path}"))?;
    }

    tmp.persist(path)
        .with_context(|| format!("cannot install {path}"))?;

    Ok(true)
}

pub fn back_up(
    path: &Utf8Path,
    suffix: &str,
    no_chown: bool,
    opts: &ApplyOpts,
) -> anyhow::Result<()> {
    ensure!(!suffix.contains("/"), "backup suffix cannot contain /");

    let suffix = if suffix == "TIMESTAMP" {
        epoch_time_as_string()
    } else {
        suffix.to_owned()
    };

    let backup_target = path.with_extension(suffix);
    tracing::debug!("Backing up to {}", backup_target);

    if !opts.noop {
        fs::rename(path, &backup_target)
            .with_context(|| format!("failed to rename {path} to {backup_target}"))?;
        if !no_chown {
            file::ensure_metadata(
                &backup_target,
                FileMetadata {
                    group: &NameOrId::Name("root".to_owned()),
                    owner: &NameOrId::Name("root".to_owned()),
                    mode: &FileMode::new("0400").context("couldn't create backup file mode")?,
                },
                opts,
            )?;
        }
    }

    Ok(())
}

fn epoch_time_as_string() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("cannot get epoch time")
        .as_secs()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino_tempfile::Utf8TempDir;
    use std::cell::Cell;
    use std::io::Write;

    fn writer(content: &'static str) -> impl FnOnce(&mut File) -> anyhow::Result<()> {
        move |f| {
            f.write_all(content.as_bytes())?;
            Ok(())
        }
    }

    fn dir_entries(dir: &Utf8TempDir) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }

    // ---------- install ----------

    #[test]
    fn install_noop_does_nothing_and_skips_write_fn() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("target.conf");
        let called = Cell::new(false);

        let res = install(
            &path,
            None,
            &ApplyOpts {
                noop: true,
                ..Default::default()
            },
            |_| {
                called.set(true);
                Ok(())
            },
        )
        .unwrap();

        assert!(res);
        assert!(!called.get(), "write_fn must not run in noop mode");
        assert!(!path.exists());
        assert!(dir_entries(&dir).is_empty());
    }

    #[test]
    fn install_creates_new_file_with_content() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("new.conf");
        assert!(install(&path, None, &ApplyOpts::default(), writer("hello\n")).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "hello\n");
    }

    #[test]
    fn install_overwrites_existing_file() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("existing.conf");
        fs::write(&path, "old").unwrap();
        install(&path, None, &ApplyOpts::default(), writer("new")).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    }

    #[test]
    fn install_leaves_no_temp_files_behind() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("clean.conf");
        install(&path, None, &ApplyOpts::default(), writer("x")).unwrap();
        assert_eq!(dir_entries(&dir), vec!["clean.conf"]);
    }

    #[test]
    fn install_write_fn_error_propagates_and_preserves_target() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("keep.conf");
        fs::write(&path, "original").unwrap();
        let err = install(&path, None, &ApplyOpts::default(), |_| {
            anyhow::bail!("boom")
        })
        .unwrap_err();

        assert!(err.to_string().contains("boom"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert_eq!(
            dir_entries(&dir),
            vec!["keep.conf"],
            "temp file should be cleaned up on failure"
        );
    }

    #[test]
    fn install_fails_when_parent_dir_missing() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("no/such/dir/file.conf");
        let err = install(&path, None, &ApplyOpts::default(), writer("x")).unwrap_err();
        assert!(err.to_string().contains("cannot create temp file"));
    }

    #[test]
    fn install_fails_when_path_has_no_parent() {
        let err =
            install(Utf8Path::new("/"), None, &ApplyOpts::default(), writer("x")).unwrap_err();

        assert!(
            err.to_string()
                .contains("cannot determine parent directory")
        );
    }

    #[test]
    fn install_with_backup_suffix_but_no_existing_file_does_not_back_up() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("fresh.conf");
        install(&path, Some("bak"), &ApplyOpts::default(), writer("x")).unwrap();
        assert_eq!(dir_entries(&dir), vec!["fresh.conf"]);
    }

    // Can't do this test because we can't chown
    // #[test]
    // fn install_backs_up_existing_file() {
    //     let dir = Utf8TempDir::new().unwrap();
    //     let path = dir.path().join("app.conf");
    //     fs::write(&path, "old").unwrap();
    //     install(&path, Some("bak"), &ApplyOpts::default(), writer("new")).unwrap();

    //     assert_eq!(fs::read_to_string(&path).unwrap(), "new");
    //     assert_eq!(
    //         fs::read_to_string(dir.path().join("app.bak")).unwrap(),
    //         "old"
    //     );
    // }

    #[test]
    fn install_write_fn_failure_does_not_create_backup() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("app.conf");
        fs::write(&path, "old").unwrap();
        let _ = install(&path, Some("bak"), &ApplyOpts::default(), |_| {
            anyhow::bail!("boom")
        });
        assert_eq!(dir_entries(&dir), vec!["app.conf"]);
    }

    // ---------- back_up ----------

    #[test]
    fn back_up_noop_does_not_touch_filesystem() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("app.conf");
        fs::write(&path, "data").unwrap();
        back_up(
            &path,
            "bak",
            true,
            &ApplyOpts {
                noop: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(dir_entries(&dir), vec!["app.conf"]);
        assert!(fs::read_to_string(&path).is_ok());
        assert_eq!(fs::read_to_string(&path).unwrap(), "data");
    }

    #[test]
    fn illegal_backup_suffix_errors() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("ghost.conf");
        let err = back_up(&path, "/etc/passwd", false, &ApplyOpts::default()).unwrap_err();
        assert!(err.to_string().contains("backup suffix cannot contain /"));
    }

    #[test]
    fn back_up_missing_source_errors() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("ghost.conf");
        let err = back_up(&path, "bak", false, &ApplyOpts::default()).unwrap_err();
        assert!(err.to_string().contains("failed to rename"));
    }

    #[test]
    fn back_up_renames_with_explicit_suffix() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("app.conf");
        fs::write(&path, "data").unwrap();
        back_up(&path, "orig", true, &ApplyOpts::default()).unwrap();
        let backup = dir.path().join("app.orig");
        assert!(!path.exists());
        assert_eq!(fs::read_to_string(&backup).unwrap(), "data");
    }

    #[test]
    fn back_up_timestamp_suffix_is_numeric_epoch() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("app.conf");
        fs::write(&path, "data").unwrap();
        back_up(&path, "TIMESTAMP", true, &ApplyOpts::default()).unwrap();
        let names = dir_entries(&dir);
        assert_eq!(names.len(), 1);
        let ext = names[0]
            .strip_prefix("app.")
            .expect("unexpected backup name");
        assert!(ext.parse::<u64>().is_ok(), "{ext} should be an epoch");
    }

    // Documents current behaviour: with_extension *replaces* the extension.
    #[test]
    fn back_up_replaces_existing_extension() {
        let dir = Utf8TempDir::new().unwrap();
        let path = dir.path().join("app.conf");
        fs::write(&path, "data").unwrap();
        back_up(&path, "bak", true, &ApplyOpts::default()).unwrap();
        assert!(dir.path().join("app.bak").exists());
        assert!(!dir.path().join("app.conf.bak").exists());
    }

    // ---------- epoch_time_as_string ----------

    #[test]
    fn epoch_time_is_plausible() {
        let secs: u64 = epoch_time_as_string().parse().expect("should be numeric");
        // After 2024-01-01
        assert!(secs > 1_704_067_200);
    }
}
