use crate::util::apply::Apply;
use common::constants::{ONE_RESOURCE_NO_CHANGE, ONE_RESOURCE_ONE_CHANGE};
use common::types::ApplyOpts;
use macros::runner::{FakeRunner, with_runner};
use std::rc::Rc;
use tester::{deserialized_example, janet2json};
use tracing_test::traced_test;

pub(crate) enum DoerTestInput<'a> {
    Literal(&'a str),
    Example(&'a str),
}

pub(crate) enum Canned<'a> {
    Out(&'a str, &'a str), // command line, stdout
    Fail(&'a str),         // command line, exits non-zero
}

pub(crate) struct DoerTest<'a> {
    pub(crate) config: DoerTestInput<'a>,
    pub(crate) query_cmds: &'a [Canned<'a>],
    pub(crate) logged: &'a [&'a str],
    pub(crate) cmds_run: &'a [&'a str],
    pub(crate) noop: bool,
    pub(crate) change_made: bool,
}

#[traced_test]
pub(crate) fn assert_actions<T>(test: DoerTest)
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
