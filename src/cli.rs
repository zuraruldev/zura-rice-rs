use crate::{
    ipc::{self, Command},
    session::{Session, SessionMode},
};

/// Parsed top-level command-line invocation for `zura-rice-rs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Invocation {
    Daemon(SessionMode),
    Ctl { mode: SessionMode, command: Command },
    Help,
    Version,
}

impl Invocation {
    /// Parses CLI arguments without inspecting ambient environment variables.
    pub fn parse<S: AsRef<str>>(args: &[S]) -> Result<Self, String> {
        let parts: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
        match parts.as_slice() {
            [] => Ok(Self::Daemon(SessionMode::Isolated)),
            ["--login"] => Ok(Self::Daemon(SessionMode::Login)),
            ["-h"]
            | ["--help"]
            | ["--login", "-h" | "--help"]
            | ["ctl", "-h" | "--help"]
            | ["ctl", "--login", "-h" | "--help"]
            | ["--login", "ctl", "-h" | "--help"] => Ok(Self::Help),
            ["-V"] | ["--version"] => Ok(Self::Version),
            ["ctl", "--login", rest @ ..] | ["--login", "ctl", rest @ ..] => {
                parse_ctl(SessionMode::Login, rest)
            }
            ["ctl", rest @ ..] => parse_ctl(SessionMode::Isolated, rest),
            _ => Err("invalid arguments; run zura-rice-rs --help".into()),
        }
    }
}

fn parse_ctl(mode: SessionMode, rest: &[&str]) -> Result<Invocation, String> {
    if rest.is_empty() || rest.contains(&"--login") {
        return Err("expected ipc command after ctl".into());
    }
    Ok(Invocation::Ctl {
        mode,
        command: Command::from_args(rest)?,
    })
}

/// Returns concise CLI usage text.
#[must_use]
pub fn help_text() -> &'static str {
    "Usage:\n\
     \x20 zura-rice-rs [--login]\n\
     \x20 zura-rice-rs ctl [--login] <command>\n\
     \x20 zura-rice-rs --login ctl <command>\n\
     \x20 zura-rice-rs -h | --help | -V | --version\n\n\
     Options:\n\
     \x20 --login        Run against the current Wayland login session (opt-in)\n\
     \x20 -h, --help     Show this help message\n\
     \x20 -V, --version  Show version information\n\n\
     Without --login, zura-rice-rs requires an isolated test session."
}

/// Returns the formatted binary version string.
#[must_use]
pub fn version_text() -> String {
    format!("zura-rice-rs {}", env!("CARGO_PKG_VERSION"))
}

/// Validates the session runtime for `mode` and sends one IPC command.
pub fn run_ctl(mode: SessionMode, command: &Command) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = Session::preflight_runtime_for(mode)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let reply = rt.block_on(ipc::send(&ipc::socket_path(&runtime), command))?;
    println!("{reply}");
    if reply.starts_with("err:") {
        return Err(reply.into());
    }
    Ok(())
}
