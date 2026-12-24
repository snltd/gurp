use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus, Output};
use std::rc::Rc;

pub trait Runner {
    fn output(&self, cmd: &mut Command) -> io::Result<Output>;
}

thread_local! {
    static RUNNER: RefCell<Option<Rc<dyn Runner>>> = const { RefCell::new(None) };
}

/// The one place a command is actually executed.
pub fn exec(cmd: &mut Command) -> io::Result<Output> {
    RUNNER.with(|r| match &*r.borrow() {
        Some(runner) => runner.output(cmd),
        None => cmd.output(),
    })
}

/// Install `runner` for the duration of `f`, restoring afterwards even on panic.
pub fn with_runner<R>(runner: Rc<dyn Runner>, f: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            RUNNER.with(|r| *r.borrow_mut() = None);
        }
    }
    RUNNER.with(|r| *r.borrow_mut() = Some(runner));
    let _reset = Reset;
    f()
}

#[derive(Default)]
pub struct FakeRunner {
    canned: HashMap<String, Output>,
    ran: RefCell<Vec<String>>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Canned successful query: this command line returns this stdout.
    pub fn on(mut self, cmdline: &str, stdout: &str) -> Self {
        self.canned
            .insert(cmdline.to_owned(), Self::out(0, stdout, ""));
        self
    }

    /// Canned failure: this command line exits 1 with this stderr.
    pub fn fail(mut self, cmdline: &str, stderr: &str) -> Self {
        self.canned
            .insert(cmdline.to_owned(), Self::out(1, "", stderr));
        self
    }

    /// Commands that weren't canned, i.e. the mutations the code tried to make.
    pub fn ran(&self) -> Vec<String> {
        self.ran.borrow().clone()
    }

    fn out(code: i32, stdout: &str, stderr: &str) -> Output {
        Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }
}

impl Runner for FakeRunner {
    fn output(&self, cmd: &mut Command) -> io::Result<Output> {
        let line = common::cmd::to_string(cmd);
        match self.canned.get(&line) {
            Some(o) => Ok(o.clone()),
            None => {
                self.ran.borrow_mut().push(line);
                Ok(Self::out(0, "", ""))
            }
        }
    }
}
