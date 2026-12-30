use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus, Output};
use std::rc::Rc;

pub fn log_error(cmd: &Command, output: Output) -> String {
    let cmd = common::cmd::to_string(cmd);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let exit_code = &output.status.code();

    tracing::error!(
        command = cmd,
        exit_code = exit_code,
        stdout = stdout,
        stderr = stderr
    );

    format!("error running external command '{cmd}'")
}

pub trait Runner {
    fn output(&self, cmd: &mut Command) -> io::Result<Output>;
    fn output_with_stdin(&self, cmd: &mut Command, stdin: &[u8]) -> io::Result<Output>;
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

pub fn exec_with_stdin(cmd: &mut Command, stdin: &[u8]) -> io::Result<Output> {
    RUNNER.with(|r| match &*r.borrow() {
        Some(runner) => runner.output_with_stdin(cmd, stdin),
        None => real_output_with_stdin(cmd, stdin),
    })
}

fn real_output_with_stdin(cmd: &mut Command, stdin: &[u8]) -> io::Result<Output> {
    use std::io::Write;
    use std::process::Stdio;

    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let mut pipe = child.stdin.take().expect("stdin was piped");

    // Write on another thread so a child that fills its output pipe
    // before it has read all its input can't deadlock us.
    std::thread::scope(|s| {
        let writer = s.spawn(move || pipe.write_all(stdin)); // pipe drops here, closing stdin
        let output = child.wait_with_output();
        writer.join().expect("stdin writer panicked")?;
        output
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
    stdin: RefCell<Vec<(String, Vec<u8>)>>,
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

    /// (command line, stdin) for every command run with stdin.
    pub fn stdin_given(&self) -> Vec<(String, String)> {
        self.stdin
            .borrow()
            .iter()
            .map(|(c, b)| (c.clone(), String::from_utf8_lossy(b).into_owned()))
            .collect()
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

    fn output_with_stdin(&self, cmd: &mut Command, stdin: &[u8]) -> io::Result<Output> {
        let line = common::cmd::to_string(cmd);
        self.stdin.borrow_mut().push((line.clone(), stdin.to_vec()));
        // canned responses still apply (e.g. to simulate failure); otherwise
        // behave like any other mutation
        match self.canned.get(&line) {
            Some(o) => Ok(o.clone()),
            None => {
                self.ran.borrow_mut().push(line);
                Ok(Self::out(0, "", ""))
            }
        }
    }
}
