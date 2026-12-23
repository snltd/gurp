use crate::types::{Plan, Step};
use anyhow::Context;
use common::cmd;
use common::constants::{ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE};
use common::types::{ApplyOpts, ApplySummary};

pub fn execute(plan: Plan, opts: &ApplyOpts) -> anyhow::Result<ApplySummary> {
    if plan.steps.is_empty() {
        tracing::debug!("{}", plan.finding);
        return Ok(ONE_RESOURCE_NO_CHANGE);
    }

    tracing::info!("{}", plan.finding);

    for Step { desc, mut cmd } in plan.steps {
        if opts.noop {
            tracing::info!("{} [noop]", desc);
            tracing::debug!(command = cmd::to_string(&cmd));
        } else {
            tracing::info!("{}", desc);
            tracing::debug!(command = cmd::to_string(&cmd));
            run_cmd!(&mut cmd)
                .with_context(|| format!("failed to run {}", cmd::to_string(&cmd)))?;
        }
    }

    Ok(ONE_RESOURCE_ONE_CHANGE)
}

#[cfg(test)]
use {
    crate::types::Apply,
    macros::runner::{FakeRunner, with_runner},
    std::rc::Rc,
    tester::{deserialized_example, janet2json},
    tracing_test::traced_test,
};

#[cfg(test)]
pub enum DoerTestInput<'a> {
    Literal(&'a str),
    Example(&'a str),
}

pub enum Canned<'a> {
    Out(&'a str, &'a str), // command line, stdout
    Fail(&'a str),         // command line, exits non-zero
}

#[cfg(test)]
pub struct DoerTest<'a> {
    pub config: DoerTestInput<'a>,
    pub query_cmds: &'a [Canned<'a>],
    pub logged: &'a [&'a str],
    pub cmds_run: &'a [&'a str],
    pub noop: bool,
    pub change_made: bool,
}

#[cfg(test)]
#[traced_test]
pub fn assert_actions<T>(test: DoerTest)
where
    T: Apply + serde::de::DeserializeOwned,
{
    let fake = Rc::new(
        test.query_cmds
            .iter()
            .fold(FakeRunner::new(), |f, c| match c {
                Canned::Out(cmd, out) => f.on(cmd, out),
                Canned::Fail(cmd) => f.fail(cmd, ""),
            }),
    );

    let sut: T = match test.config {
        DoerTestInput::Example(path) => deserialized_example(path),
        DoerTestInput::Literal(str) => {
            let conf = janet2json(str);
            serde_json::from_str(&conf)
                .unwrap_or_else(|e| panic!("could not deserialize json: {}\nError: {}", conf, e))
        }
    };

    let summary = with_runner(fake.clone(), || {
        sut.apply(&ApplyOpts {
            noop: test.noop,
            ..Default::default()
        })
    })
    .unwrap_or_else(|e| panic!("apply failed: {e:?}"));

    assert_eq!(fake.ran(), test.cmds_run);

    for log_line in test.logged {
        assert!(logs_contain(log_line), "logs did not contain '{log_line}'",);
    }

    if test.change_made {
        assert_eq!(summary, ONE_RESOURCE_ONE_CHANGE, "did not return a change");
    } else {
        assert_eq!(
            summary, ONE_RESOURCE_NO_CHANGE,
            "returned unexpected change"
        );
    }
}
