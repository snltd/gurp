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

#[cfg(test)]
pub struct DoerTest<'a> {
    pub config: DoerTestInput<'a>,
    pub state_command: &'a str,
    pub state_output: &'a str,
    pub log_lines: &'a [&'a str],
    pub commands: &'a [&'a str],
    pub changed: bool,
}

#[cfg(test)]
#[track_caller]
#[traced_test]
pub fn assert_actions<T>(test: DoerTest)
where
    T: Apply + serde::de::DeserializeOwned,
{
    let fake = Rc::new(FakeRunner::new().on(test.state_command, test.state_output));

    let sut: T = match test.config {
        DoerTestInput::Example(path) => deserialized_example(path),
        DoerTestInput::Literal(str) => {
            let conf = janet2json(str);
            serde_json::from_str(&conf)
                .unwrap_or_else(|e| panic!("could not deserialize json: {}\nError: {}", conf, e))
        }
    };

    let summary = with_runner(fake.clone(), || sut.apply(&ApplyOpts::default())).unwrap();

    assert_eq!(fake.ran(), test.commands);

    for log_line in test.log_lines {
        assert!(logs_contain(log_line), "logs did not contain '{log_line}'",);
    }

    if test.changed {
        assert_eq!(summary, ONE_RESOURCE_ONE_CHANGE, "did not return a change");
    } else {
        assert_eq!(
            summary, ONE_RESOURCE_NO_CHANGE,
            "returned unexpected change"
        );
    }
}
