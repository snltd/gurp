use crate::util::{Action, Detail, Plan, Step, plan};
use anyhow::bail;
use common::constants::CRONTAB_BIN;
use common::types::{ApplyOpts, ApplySummary};
use os_types::GurpId;
use serde::Deserialize;
use std::fmt;

const TAG_LINE: &str = "# gurp managed ID";

#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(untagged)]
pub enum StrOrNumber {
    Str(String),
    Number(u32),
}

impl fmt::Display for StrOrNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StrOrNumber::Str(s) => write!(f, "{s}"),
            StrOrNumber::Number(n) => write!(f, "{n}"),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(PartialEq))]
pub struct CronEnsure {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: String,
    pub user: String,
    #[serde(flatten)]
    pub props: CronProps,
}

type Crontab = String;

#[derive(Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(test, derive(PartialEq))]
pub struct CronProps {
    pub minute: StrOrNumber,
    pub hour: StrOrNumber,
    pub day_of_month: StrOrNumber,
    pub month_of_year: StrOrNumber,
    pub day_of_week: StrOrNumber,
    pub command: String,
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub struct CronRemove {
    #[serde(rename = "_id")]
    pub id: GurpId,
    pub name: String,
    pub user: String,
}

impl CronEnsure {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let current_crontab = query(&self.user)?;
        plan::reconcile(self.plan(&current_crontab), opts)
    }

    fn plan(&self, current_crontab: &str) -> Plan {
        let CronProps {
            minute,
            day_of_month,
            hour,
            month_of_year,
            day_of_week,
            command,
        } = &self.props;

        let entry =
            format!("{minute} {hour} {day_of_month} {month_of_year} {day_of_week} {command}");

        common_plan(
            current_crontab,
            &reconcile_crontab_ensure(current_crontab, &marker(&self.id), &entry),
            &self.user,
            &self.name,
        )
    }
}

impl CronRemove {
    pub fn apply(&self, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
        let current_crontab = query(&self.user)?;
        plan::reconcile(self.plan(&current_crontab), opts)
    }

    fn plan(&self, current_crontab: &str) -> Plan {
        let new_crontab = reconcile_crontab_remove(current_crontab, &marker(&self.id));

        if new_crontab.is_empty() {
            Plan::change(
                format!("{} {}: remove", self.user, self.name),
                vec![Step::new(
                    format!("{}: no jobs left, removing crontab", self.user),
                    Action::Run(cmd!(CRONTAB_BIN, "-u", &self.user, "-r")),
                    None,
                )],
            )
        } else {
            common_plan(
                current_crontab,
                &reconcile_crontab_remove(&new_crontab, &marker(&self.id)),
                &self.user,
                &self.name,
            )
        }
    }
}

/// raw crontab for the given user. If they don't have one, pass back an empty string. Error
/// if `crontab` bails for any other reason.
fn query(username: &str) -> anyhow::Result<String> {
    let mut cmd = cmd!(CRONTAB_BIN, "-u", username, "-l");
    match macros::runner::exec(&mut cmd) {
        Ok(result) => {
            let stdout = String::from_utf8_lossy(&result.stdout).trim().to_owned();
            let stderr = String::from_utf8_lossy(&result.stderr).trim().to_owned();

            if result.status.success() {
                Ok(stdout)
            } else {
                if stderr.contains("can't open your crontab file") {
                    Ok(String::new())
                } else {
                    bail!("crontab error: {}", stderr)
                }
            }
        }
        Err(e) => {
            bail!("crontab error: {e}")
        }
    }
}

fn marker(id: &GurpId) -> String {
    format!("{TAG_LINE} {}", id)
}

fn common_plan(current_crontab: &str, new_crontab: &str, user: &str, name: &str) -> Plan {
    if new_crontab == current_crontab {
        Plan::unchanged(format!("{} {}: correct", user, name))
    } else {
        Plan::change(
            format!("{} {}: modifying", user, name),
            vec![Step::new(
                format!("{}: updating crontab", user),
                Action::RunWithStdin {
                    cmd: cmd_with_stdin!(CRONTAB_BIN, "-u", &user),
                    to_stdin: format!("{}\n", new_crontab).into(),
                },
                Some(Detail {
                    description: Some(format!("{} crontab", user)),
                    original: Some(current_crontab.to_owned()),
                    config: new_crontab.to_owned(),
                }),
            )],
        )
    }
}

fn reconcile_crontab_ensure(raw: &str, marker: &str, entry: &str) -> Crontab {
    match marker_line(raw, marker) {
        None => {
            if raw.is_empty() {
                format!("{marker}\n{entry}")
            } else {
                format!("{}\n{marker}\n{entry}", raw.trim())
            }
        }
        Some(n) => {
            let mut lines: Vec<_> = raw.lines().collect();
            let current = lines[n];
            if current != entry {
                lines[n + 1] = entry;
            }
            lines.join("\n")
        }
    }
}

fn reconcile_crontab_remove(raw: &str, marker: &str) -> Crontab {
    match marker_line(raw, marker) {
        None => raw.to_owned(),
        Some(n) => raw
            .lines()
            .enumerate()
            .filter_map(|(i, l)| if i < n || i > n + 1 { Some(l) } else { None })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn marker_line(raw: &str, marker: &str) -> Option<usize> {
    for (i, l) in raw.lines().enumerate() {
        if l == marker {
            return Some(i);
        }
    }

    None
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::util::spec_helper::DoerTest;
    use indoc::indoc;
    use macros::runner::{FakeRunner, with_runner};
    use pretty_assertions::assert_eq;
    use std::rc::Rc;

    const QUERY_EXISTS: &str = "/bin/crontab -u lp -l";

    #[test]
    fn ensure_when_crontab_does_not_exist() {
        DoerTest::example("cron/ensure-print-job.janet")
            .query_fails_with(QUERY_EXISTS, "crontab: can't open your crontab file")
            .runs_with_stdin(
                "/bin/crontab -u lp",
                indoc! { r#"
                    # gurp managed ID /NO-ROLE/cron/print-job
                    6 4 * * 5 /bin/print-thing arg1 arg2 arg3
                    "#
                },
            )
            .runs("/bin/crontab -u lp")
            .logs("lp example: modifying")
            .logs("lp: updating crontab")
            .assert::<CronEnsure>();
    }

    #[test]
    fn ensure_when_crontab_is_not_empty_but_job_does_not_exist() {
        DoerTest::example("cron/ensure-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    * * * * * /five/star/cron/job/will-run-again
                "#
                },
            )
            .runs_with_stdin(
                "/bin/crontab -u lp",
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    * * * * * /five/star/cron/job/will-run-again
                    # gurp managed ID /NO-ROLE/cron/print-job
                    6 4 * * 5 /bin/print-thing arg1 arg2 arg3
                "#
                },
            )
            .runs("/bin/crontab -u lp")
            .logs("lp example: modifying")
            .logs("lp: updating crontab")
            .assert::<CronEnsure>();
    }

    #[test]
    fn ensure_when_job_exists_but_is_incorrect() {
        DoerTest::example("cron/ensure-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    * * * * * /five/star/cron/job/will-run-again
                    # gurp managed ID /NO-ROLE/cron/print-job
                    1 2 3 4 5 /bin/print-thing arg1 arg2 arg3
                "#
                },
            )
            .runs_with_stdin(
                "/bin/crontab -u lp",
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    * * * * * /five/star/cron/job/will-run-again
                    # gurp managed ID /NO-ROLE/cron/print-job
                    6 4 * * 5 /bin/print-thing arg1 arg2 arg3
                "#
                },
            )
            .runs("/bin/crontab -u lp")
            .logs("lp example: modifying")
            .logs("lp: updating crontab")
            .assert::<CronEnsure>();
    }

    #[test]
    fn ensure_when_job_exists_but_is_incorrect_noop() {
        DoerTest::example("cron/ensure-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    * * * * * /five/star/cron/job/will-run-again
                    # gurp managed ID /NO-ROLE/cron/print-job
                    1 2 3 4 5 /bin/print-thing arg1 arg2 arg3
                "#
                },
            )
            .noop()
            .logs("lp example: modifying")
            .logs("lp: updating crontab [noop]")
            .assert::<CronEnsure>();
    }

    #[test]
    fn ensure_when_job_exists_and_is_correct() {
        DoerTest::example("cron/ensure-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    # gurp managed ID /NO-ROLE/cron/print-job
                    6 4 * * 5 /bin/print-thing arg1 arg2 arg3
                    * * * * * /five/star/cron/job/will-run-again
                "#
                },
            )
            .logs("lp example: correct")
            .no_change()
            .assert::<CronEnsure>();
    }

    // --- remove tests

    #[test]
    fn remove_when_job_exists_and_is_the_only_job() {
        DoerTest::example("cron/remove-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    # gurp managed ID /NO-ROLE/cron/print-job
                    6 4 * * 5 /bin/print-thing arg1 arg2 arg3
                "#
                },
            )
            .runs("/bin/crontab -u lp -r")
            .logs("lp print-job: remove")
            .logs("lp: no jobs left, removing crontab")
            .assert::<CronRemove>();
    }

    #[test]
    fn remove_when_job_exists_but_there_are_others() {
        DoerTest::example("cron/remove-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    # gurp managed ID /NO-ROLE/cron/print-job
                    6 4 * * 5 /bin/print-thing arg1 arg2 arg3
                    * * * * * /five/star/cron/job/will-run-again
                "#
                },
            )
            .runs_with_stdin(
                "/bin/crontab -u lp",
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    * * * * * /five/star/cron/job/will-run-again
                "#
                },
            )
            .runs("/bin/crontab -u lp")
            .logs("lp print-job: modifying")
            .logs("lp: updating crontab")
            .assert::<CronRemove>();
    }

    #[test]
    fn remove_when_job_exists_noop() {
        DoerTest::example("cron/remove-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    # gurp managed ID /NO-ROLE/cron/print-job
                    6 4 * * 5 /bin/print-thing arg1 arg2 arg3
                    * * * * * /five/star/cron/job/will-run-again
                "#
                },
            )
            .noop()
            .logs("lp print-job: modifying")
            .logs("lp: updating crontab [noop]")
            .assert::<CronRemove>();
    }

    // --- failures

    #[test]
    fn query_failure_still_errors_in_noop() {
        // queries always run, so noop can't hide a broken query
        DoerTest::example("cron/ensure-print-job.janet")
            .query_fails_with(QUERY_EXISTS, "crontab: permission denied")
            .noop()
            .errors_with("permission denied")
            .assert::<CronEnsure>();
    }

    // --- unit tests

    #[test]
    fn query_returns_crontab_text() {
        let fake = Rc::new(FakeRunner::new().on(QUERY_EXISTS, "0 1 * * * /bin/true\n"));
        let out = with_runner(fake, || query("lp")).unwrap();
        assert_eq!(out, "0 1 * * * /bin/true");
    }

    #[test]
    fn query_no_crontab_is_empty() {
        let fake = Rc::new(
            FakeRunner::new().fail(QUERY_EXISTS, "crontab: can't open your crontab file\n"),
        );
        assert_eq!(with_runner(fake, || query("lp")).unwrap(), "");
    }

    #[test]
    fn query_other_failure_is_error() {
        let fake = Rc::new(FakeRunner::new().fail(QUERY_EXISTS, "crontab: permission denied"));
        let err = with_runner(fake, || query("lp")).unwrap_err();
        assert!(err.to_string().contains("permission denied"));
    }

    // --- crontab manipulation unit tests

    #[test]
    fn remove_when_job_does_not_exist() {
        DoerTest::example("cron/remove-print-job.janet")
            .query(
                QUERY_EXISTS,
                indoc! { r#"
                    1 2 3 4 5 /some/job
                    * * * * * /five/star/cron/job/will-run-again
                "#
                },
            )
            .logs("lp print-job: correct")
            .no_change()
            .assert::<CronRemove>();
    }

    #[test]
    fn ensure_adds_new_cron_job() {
        let original = indoc! {"
                 1 2 3 4 5 do_thing
                 2 2 3 4 5 do_other_thing
                 "};

        let expected = indoc! {"
                1 2 3 4 5 do_thing
                2 2 3 4 5 do_other_thing
                # gurp managed ID /NO-ROLE/cron/test
                4 1,12 * * 1-5 /bin/command >/var/log/file"
        };

        assert_eq!(
            expected,
            reconcile_crontab_ensure(
                original,
                &marker_str(),
                "4 1,12 * * 1-5 /bin/command >/var/log/file"
            )
        );
    }

    #[test]
    fn ensure_changes_existing_job() {
        let original = indoc! {"
                1 2 3 4 5 do_thing
                # gurp managed ID /NO-ROLE/cron/test
                5 4 3 2 1 wrong_command
                2 2 3 4 5 do_other_thing
                "};

        let expected = indoc! {"
                1 2 3 4 5 do_thing
                # gurp managed ID /NO-ROLE/cron/test
                4 1,12 * * 1-5 /bin/command >/var/log/file
                2 2 3 4 5 do_other_thing"};

        assert_eq!(
            expected,
            reconcile_crontab_ensure(
                original,
                &marker_str(),
                "4 1,12 * * 1-5 /bin/command >/var/log/file"
            )
        );
    }

    #[test]
    fn ensure_changes_existing_job_at_end_of_crontab() {
        let original = indoc! {"
                1 2 3 4 5 do_thing
                # gurp managed ID /NO-ROLE/cron/test
                5 4 3 2 1 wrong_command"
        };

        let expected = indoc! {"
                1 2 3 4 5 do_thing
                # gurp managed ID /NO-ROLE/cron/test
                4 1,12 * * 1-5 /bin/command >/var/log/file"
        };

        assert_eq!(
            expected,
            reconcile_crontab_ensure(
                original,
                &marker_str(),
                "4 1,12 * * 1-5 /bin/command >/var/log/file"
            )
        );
    }

    #[test]
    fn remove_takes_out_old_job() {
        let original = indoc! {"
                1 2 3 4 5 do_thing
                # gurp managed ID /NO-ROLE/cron/test
                4 1,12 * * 1-5 /bin/command >/var/log/file
                2 2 3 4 5 do_other_thing"
        };

        let expected = indoc! {"
                1 2 3 4 5 do_thing
                2 2 3 4 5 do_other_thing"
        };

        assert_eq!(expected, reconcile_crontab_remove(original, &marker_str(),));
    }

    #[test]
    fn remove_does_nothing_when_job_is_not_there() {
        let original = indoc! {"
                1 2 3 4 5 do_thing
                2 2 3 4 5 do_other_thing"
        };

        assert_eq!(original, reconcile_crontab_remove(original, &marker_str(),));
    }

    fn marker_str() -> String {
        marker(&GurpId::new("/NO-ROLE/cron/test").unwrap()).to_string()
    }
}
