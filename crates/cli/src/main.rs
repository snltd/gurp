use camino::Utf8PathBuf;
use clap::{Args, CommandFactory, Parser, Subcommand};
use clap_complete::generate;
use clap_complete::shells::{Bash, Fish, Zsh};
use common::types::{
    ApplyClientOpts, ApplyOpts, ApplyOutputOpts, ApplyTelemetryOpts, ApplyVmOpts, CompileOpts,
    ServerOpts,
};
use gurptel::init;
use std::process::ExitCode;
use util::file;

#[derive(Parser)]
#[clap(version, about = "Gurp configures illumos systems", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Args, Debug)]
struct TelemetryOpts {
    /// HTTP POST OpenTelemetry metrics to this host
    #[arg(short = 'M', long)]
    metrics_to: Option<String>,
    /// HTTP POST OpenTelemetry logs to this host
    #[arg(short = 'L', long)]
    logs_to: Option<String>,
}

#[derive(Args, Debug)]
struct VmOpts {
    /// Set the *syspath* dyn (defaults to cwd)
    #[arg(long, default_value_t = file::current_dir().expect("cannot get cwd"))]
    syspath: Utf8PathBuf,
    /// Set the :gurp-config-root dyn (defaults to cwd)
    #[arg(long, default_value_t = file::current_dir().expect("cannot get cwd"))]
    gurp_config_root: Utf8PathBuf,
}

#[derive(Args, Debug)]
struct NoColour {
    /// Do not use any ANSI colouring
    #[arg(short = 'C', long, alias = "no-color")]
    no_colour: bool,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Configure this host according to the supplied configuration
    Apply {
        /// Get config from a Gurp server
        #[arg(short = 's', long = "server")]
        server: Option<String>,
        /// Host name or class to use when fetching config from server
        #[arg(short = 'H', long = "host", requires = "server")]
        host: Option<String>,
        /// Use a pre-compiled JSON config, which may be local or remote
        #[arg(short = 'p', long = "precompiled")]
        precompiled: bool,
        /// Use a local pre-compiled Janet jimage as config
        #[arg(short = 'i', long = "image", conflicts_with = "server")]
        image: bool,
        /// Say what would happen, without actually doing it
        #[arg(short, long)]
        noop: bool,
        /// Set the *syspath* dyn (defaults to parent of HOST_CONFIG_FILE, or cwd if used with --execute)
        #[arg(long, conflicts_with = "server")]
        syspath: Option<Utf8PathBuf>,
        /// Set the :gurp-config-root dyn (defaults parent of HOST_CONFIG_FILE, or cwd if used with --execute)
        #[arg(long, conflicts_with = "server")]
        gurp_config_root: Option<Utf8PathBuf>,
        /// Define a constant which can be accessed from config
        #[arg(short = 'D', long = "define")]
        define: Vec<String>,
        /// Dump intermediate config files to stdout
        #[arg(long, alias = "dump-config")]
        dump_configs: bool,
        /// When files change, dump diffs to stdout
        #[arg(long, alias = "dump-diff")]
        dump_diffs: bool,
        /// When dumping configs or diffs, use syntax colouring where supported
        #[arg(short = 'C', long, alias = "color")]
        colour: bool,
        /// When dumping configs, number lines
        #[arg(short = 'N', long)]
        line_no: bool,
        /// Turn all ensures into removes. Use with extreme caution
        #[arg(long)]
        destroy_everything_you_touch: bool,
        /// Execute a literal snippet of Janet config
        #[arg(short = 'e', long, alias = "execute")]
        exec: Option<String>,
        /// Do not check for or use a lockfile
        #[arg(long)]
        no_lock: bool,
        /// Do not update Gurp, even if directed to by the config
        #[arg(short = 'U', long)]
        no_update: bool,
        /// Do not write a JSON report at the end of the run
        #[arg(long)]
        no_report: bool,
        /// Perform a no-op check run before application
        #[arg(long)]
        pre_run_noop: bool,
        /// If changes are made, re-run the apply phase, erroring if changes occur on the re-run
        #[arg(long)]
        post_run_noop: bool,
        /// Run remove actions BEFORE ensure actions
        #[arg(long = "remove-first")]
        remove_first: bool,
        /// Only apply resources whose IDs match this regex
        #[arg(long = "only")]
        only: Option<String>,
        /// Run after a random delay up to a maximum of this many seconds
        #[arg(short = 'S', long)]
        splay: Option<u64>,
        #[command(flatten)]
        telemetry: TelemetryOpts,
        /// Host configuration file. Required unless using --server or --exec
        #[arg(
            required_unless_present = "server",
            conflicts_with = "server",
            required_unless_present = "exec",
            conflicts_with = "exec"
        )]
        host_config_file: Option<Utf8PathBuf>,
    },
    /// Check the validity of a Janet config
    Check { path: Utf8PathBuf },
    /// Compile a Janet host description
    Compile {
        /// When displaying compiled config, number lines
        #[arg(short = 'N', long)]
        line_no: bool,
        /// When displaying compiled Janet, use syntax colouring
        #[arg(short = 'C', long, alias = "color")]
        colour: bool,
        /// Output in the given format: 'jimage', 'janet', or 'json'
        #[arg(short, long, required = true, default_value = "json")]
        format: String,
        /// Output file for compiled config (required for jimage, optional for others)
        #[arg(short = 'o', long = "output-file")]
        output_file: Option<Utf8PathBuf>,
        /// Host configuration file
        #[arg(required = true)]
        host_config_file: Utf8PathBuf,
    },
    /// Generate shell completions
    Completions {
        #[arg(required = true)]
        shell: String,
    },
    /// Describe a resource type
    Describe {
        #[command(flatten)]
        no_colour: NoColour,
        /// Resource type you wish to see described
        #[arg(required = true)]
        resource: String,
    },
    /// List the doers in this version of Gurp
    Doers {
        #[command(flatten)]
        no_colour: NoColour,
    },
    /// List the facts in this version of Gurp
    Facts {
        #[command(flatten)]
        no_colour: NoColour,
    },
    /// Open a Janet REPL with the Gurp library already loaded into the root environment
    Repl {
        #[command(flatten)]
        vm_opts: VmOpts,
        /// Define a constant which can be accessed from the REPL
        #[arg(short = 'D', long = "define")]
        define: Vec<String>,
    },
    /// Run Gurp in Server mode
    Server {
        #[command(flatten)]
        telemetry: TelemetryOpts,
        /// Where to find host configuration files
        #[arg(short, long, required = true)]
        config_dir: Utf8PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    if let Err(e) = util::setup::gurp_dirs() {
        eprintln!("ERROR in setup: {e}");
        return ExitCode::FAILURE;
    }

    match cli.command {
        Commands::Apply {
            colour,
            define,
            destroy_everything_you_touch,
            dump_configs,
            dump_diffs,
            exec,
            gurp_config_root,
            host_config_file,
            host,
            image,
            line_no,
            no_lock,
            no_report,
            no_update,
            noop,
            only,
            post_run_noop,
            pre_run_noop,
            precompiled,
            remove_first,
            server,
            splay,
            syspath,
            telemetry,
        } => {
            let opts = ApplyOpts {
                noop,
                precompiled,
                exec,
                image,
                no_lock,
                no_report,
                no_update,
                pre_run_noop,
                post_run_noop,
                remove_first,
                splay,
                only,
                output: ApplyOutputOpts {
                    colour,
                    line_no,
                    dump_configs,
                    dump_diffs,
                },
                syspath,
                gurp_config_root,
                vm: ApplyVmOpts {
                    destroy_everything_you_touch,
                    define,
                    ..Default::default()
                },
                client: ApplyClientOpts { server, host },
                gurp_dir_tmp: None,
                telemetry: ApplyTelemetryOpts {
                    metrics_to: telemetry.metrics_to,
                    logs_to: telemetry.logs_to,
                },
            };

            let providers = match init::init_telemetry("gurp", &opts.telemetry) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("error initialising telemetry: {e}");
                    return ExitCode::FAILURE;
                }
            };

            cmd::apply::command::run(host_config_file.as_deref(), &opts, providers)
        }
        Commands::Check { path } => cmd::check::run(&path),
        Commands::Compile {
            line_no,
            host_config_file,
            format,
            output_file,
            colour,
        } => {
            let opts = CompileOpts {
                line_no,
                format,
                output_file,
                colour,
            };

            init::init_stdout_logging();
            cmd::compile::run(&host_config_file, &opts)
        }
        Commands::Completions { shell } => {
            match shell.as_str() {
                "bash" => {
                    generate(Bash, &mut Cli::command(), "gurp", &mut std::io::stdout());
                }
                "fish" => {
                    generate(Fish, &mut Cli::command(), "gurp", &mut std::io::stdout());
                }
                "zsh" => {
                    generate(Zsh, &mut Cli::command(), "gurp", &mut std::io::stdout());
                }
                _ => {
                    eprintln!("unsupported shell");
                    return ExitCode::FAILURE;
                }
            }
            ExitCode::SUCCESS
        }
        Commands::Describe {
            resource,
            no_colour,
        } => cmd::describe::run(&resource, no_colour.no_colour),
        Commands::Doers { no_colour } => cmd::doers::run(no_colour.no_colour),
        Commands::Facts { no_colour } => cmd::facts::run(no_colour.no_colour),
        Commands::Repl { define, vm_opts } => {
            let vm_opts = ApplyVmOpts {
                define,
                syspath: vm_opts.syspath,
                gurp_config_root: vm_opts.gurp_config_root,
                destroy_everything_you_touch: false,
            };
            cmd::repl::run(&vm_opts)
        }
        Commands::Server {
            config_dir,
            telemetry,
        } => {
            let providers = match init::init_telemetry(
                "gurp.server",
                &ApplyTelemetryOpts {
                    metrics_to: telemetry.metrics_to,
                    logs_to: telemetry.logs_to,
                },
            ) {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("error initialising telemetry: {e}");
                    return ExitCode::FAILURE;
                }
            };

            cmd::server::command::run(ServerOpts { config_dir }, providers)
        }
    }
}
