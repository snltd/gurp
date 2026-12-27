//! Collections of types mostly relating to user input

use anyhow::Context;
use camino::{Utf8Path, Utf8PathBuf};
use os_types::GurpId;
use std::collections::BTreeSet;
use std::ops::{Add, AddAssign};

/// CLI options for the apply command
#[derive(Debug, Default, Clone)]
pub struct ApplyOpts {
    pub noop: bool,
    pub precompiled: bool,
    pub image: bool,
    pub exec: Option<String>,
    pub no_lock: bool,
    pub no_report: bool,
    pub no_update: bool,
    pub pre_run_noop: bool,
    pub post_run_noop: bool,
    pub remove_first: bool,
    pub only: Option<String>,
    pub output: ApplyOutputOpts,
    pub vm: ApplyVmOpts,
    pub client: ApplyClientOpts,
    pub splay: Option<u64>,
    pub syspath: Option<Utf8PathBuf>,
    pub gurp_config_root: Option<Utf8PathBuf>,
    pub gurp_dir_tmp: Option<Utf8PathBuf>, // for tests
    pub telemetry: ApplyTelemetryOpts,
}

/// User-supplied flags which affect Gurp's output
#[derive(Debug, Default, Clone)]
pub struct ApplyOutputOpts {
    pub colour: bool,
    pub line_no: bool,
    pub dump_configs: bool,
    pub dump_diffs: bool,
}

/// User-supplied flags which affect the behaviour of the Janet VM
#[derive(Debug, Default, Clone)]
pub struct ApplyVmOpts {
    pub define: Vec<String>,
    pub syspath: Utf8PathBuf,
    pub gurp_config_root: Utf8PathBuf,
    pub destroy_everything_you_touch: bool,
}

impl ApplyVmOpts {
    pub fn from_file(path: &Utf8Path) -> anyhow::Result<Self> {
        let host_file = path
            .canonicalize_utf8()
            .with_context(|| format!("cannot canonicalize from_file {path}"))?;

        let host_config_dir = host_file
            .parent()
            .with_context(|| format!("cannot get parent of {host_file}"))?;

        Self::from_dir(host_config_dir)
    }

    pub fn from_dir(path: &Utf8Path) -> anyhow::Result<Self> {
        let dir = path
            .canonicalize_utf8()
            .with_context(|| format!("cannot canonicalize from_dir {path}"))?
            .to_owned();

        let ret = Self {
            syspath: dir.clone(),
            gurp_config_root: dir,
            ..Default::default()
        };

        Ok(ret)
    }
}

/// User-supplied flags which tell Gurp where to send logs and metrics
#[derive(Debug, Default, Clone)]
pub struct ApplyTelemetryOpts {
    pub metrics_to: Option<String>,
    pub logs_to: Option<String>,
}

/// User-supplied flags which affect behaviour in client mode
#[derive(Debug, Default, Clone)]
pub struct ApplyClientOpts {
    pub server: Option<String>, // client mode only
    pub host: Option<String>,   // currently client mode only
}

/// CLI options for the compile command
#[derive(Debug, Default)]
pub struct CompileOpts {
    pub colour: bool,
    pub format: String,
    pub line_no: bool,
    pub output_file: Option<Utf8PathBuf>,
}

/// CLI options for the server command
#[derive(Debug)]
pub struct ServerOpts {
    pub config_dir: Utf8PathBuf,
}

/// Every doer returns an ApplySummary. The apply command sums them for a report.
#[derive(Debug, Default, PartialEq, Copy, Clone)]
pub struct ApplySummary {
    pub resources: Resources,
    pub changes: Changes,
}

impl Add for ApplySummary {
    type Output = ApplySummary;

    fn add(self, other: ApplySummary) -> ApplySummary {
        ApplySummary {
            resources: self.resources + other.resources,
            changes: self.changes + other.changes,
        }
    }
}

impl AddAssign for ApplySummary {
    fn add_assign(&mut self, other: ApplySummary) {
        self.resources += other.resources;
        self.changes += other.changes;
    }
}

pub type ApplyResult = anyhow::Result<(ApplySummary, ChangedIds)>;

/// Compilation can fail at numerous points. We use this enum to tell the user where.
#[derive(Debug, thiserror::Error)]
pub enum CompileError {
    #[error("compilation error: {message}")]
    Compile { message: String, trace: Vec<String> },
    #[error("network error: {0}")]
    Network(#[source] NetworkError),
    #[error("I/O error: {0}")]
    Io(#[source] std::io::Error),
    #[error("missing file error: {0}")]
    FileNotFound(Utf8PathBuf),
    #[error("client create error: {0}")]
    ClientCreate(#[source] anyhow::Error),
    #[error("compile error: {0}")]
    Other(#[source] anyhow::Error),
}

impl CompileError {
    pub fn trace(&self) -> Option<&[String]> {
        match self {
            CompileError::Compile { trace, .. } => Some(trace),
            _ => None,
        }
    }
}

impl CompileError {
    pub fn is_retryable(&self) -> bool {
        match self {
            CompileError::Network(e) => e.is_retryable(),
            _ => false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NetworkError {
    #[error("HTTP error: {0}")]
    Http(u16),
    #[error("transport error: {0}")]
    Transport(String),
}

impl NetworkError {
    pub fn is_retryable(&self) -> bool {
        match self {
            NetworkError::Http(code) => matches!(code, 429 | 503 | 504),
            NetworkError::Transport(_) => true,
        }
    }
}

/// Specific types for ApplySummary
pub type Changes = u32;
pub type Resources = u32;
pub type Changed = bool;

/// Specifics to avoid stringly typing things
pub type JsonConfig = String;
pub type VlanID = u16;
pub type ChangedIds = BTreeSet<GurpId>;

pub type GurpMetric<'a> = (&'a str, &'a str, u128); //
