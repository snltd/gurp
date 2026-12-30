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
    Fail(&'a str, &'a str), // command line, stderr
                           // WithStdin(&'a str, &'a str), // command line with stdin
}

// pub(crate) type CmdWithStdin<'a> = (&'a str, &'a str);

pub(crate) struct DoerTest<'a> {
    config: DoerTestInput<'a>,
    query_cmds: Vec<Canned<'a>>,
    logged: Vec<&'a str>,
    cmds_run: Vec<&'a str>,
    cmds_run_with_stdin: Vec<(&'a str, &'a str)>,
    noop: bool,
    no_change: bool,
    expect_err: Option<&'a str>,
}

impl<'a> DoerTest<'a> {
    /// A path to a Gurp example config, relative to janet/examples/
    pub(crate) fn example(path: &'a str) -> Self {
        Self::new(DoerTestInput::Example(path))
    }

    /// A literal snippet of Gurp config
    pub(crate) fn literal(janet: &'a str) -> Self {
        Self::new(DoerTestInput::Literal(janet))
    }

    /// Create a doer test, using the builder pattern
    fn new(config: DoerTestInput<'a>) -> Self {
        Self {
            config,
            query_cmds: Vec::new(),
            logged: Vec::new(),
            cmds_run: Vec::new(),
            cmds_run_with_stdin: Vec::new(),
            expect_err: None,
            noop: false,
            no_change: false,
        }
    }

    /// A query the doer will make, and its output
    pub(crate) fn query(mut self, cmd: &'a str, out: &'a str) -> Self {
        self.query_cmds.push(Canned::Out(cmd, out));
        self
    }

    /// A query that exits non-zero
    pub(crate) fn query_fails(self, cmd: &'a str) -> Self {
        self.query_fails_with(cmd, "")
    }

    /// A query that exits non-zero, printing this on stderr
    pub(crate) fn query_fails_with(mut self, cmd: &'a str, stderr: &'a str) -> Self {
        self.query_cmds.push(Canned::Fail(cmd, stderr));
        self
    }

    /// A *pattern* which will be looked for in the logs.
    pub(crate) fn logs(mut self, line: &'a str) -> Self {
        self.logged.push(line);
        self
    }

    /// A mutating command the doer should run. Add multiples in order.
    pub(crate) fn runs(mut self, cmd: &'a str) -> Self {
        self.cmds_run.push(cmd);
        self
    }

    pub(crate) fn runs_with_stdin(mut self, cmd: &'a str, text: &'a str) -> Self {
        self.cmds_run_with_stdin.push((cmd, text));
        self
    }

    /// Specify that the test should be a no-op
    pub(crate) fn noop(mut self) -> Self {
        self.noop = true;
        self
    }

    /// Specify that Gurp should not see a change in this test
    pub(crate) fn no_change(mut self) -> Self {
        self.no_change = true;
        self
    }

    /// The doer should fail, and the full error chain should contain this message
    pub(crate) fn errors_with(mut self, want: &'a str) -> Self {
        self.expect_err = Some(want);
        self
    }

    pub(crate) fn assert<T>(self)
    where
        T: Apply + serde::de::DeserializeOwned,
    {
        assert_actions::<T>(self)
    }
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
                Canned::Fail(cmd, stderr) => f.fail(cmd, stderr),
                _ => todo!(),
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

    let result = with_runner(fake.clone(), || {
        sut.apply(&ApplyOpts {
            noop: test.noop,
            ..Default::default()
        })
    });

    if let Some(want) = test.expect_err {
        let err = result.expect_err("apply should have failed, but succeeded");
        let chain = format!("{err:#}");
        assert!(
            chain.contains(want),
            "error chain {chain:?} does not contain {want:?}"
        );
        assert_eq!(fake.ran(), test.cmds_run, "commands run before the failure");
        return;
    }

    let summary = result.unwrap_or_else(|e| panic!("apply failed: {e:?}"));

    assert_eq!(fake.ran(), test.cmds_run);

    let got = fake.stdin_given();
    let got: Vec<(&str, &str)> = got.iter().map(|(c, s)| (c.as_str(), s.as_str())).collect();
    assert_eq!(got, test.cmds_run_with_stdin);

    for log_line in test.logged {
        assert!(logs_contain(log_line), "logs did not contain '{log_line}'",);
    }

    if test.no_change {
        assert_eq!(
            summary, ONE_RESOURCE_NO_CHANGE,
            "returned unexpected change"
        );
    } else {
        assert_eq!(summary, ONE_RESOURCE_ONE_CHANGE, "did not return a change");
    }
}
