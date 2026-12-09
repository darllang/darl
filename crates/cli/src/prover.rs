//! External provers: programs that decide the residual constraints ranges
//! cannot, such as `darl-knight prove`, over the protocol of
//! `darl::protocol`, so the deciding can live outside this repository.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use color_eyre::eyre::{WrapErr, bail};
use darl::protocol::{read_verdict, request_json};
use darl::sema::{Residual, Verdict};

use super::Result;

// ========================================================================
// Constants
// ========================================================================

/// Why a question has no answer once the prover cannot be started.
const NO_PROVER: &str = "no prover";

// ========================================================================
// Data Structures
// ========================================================================

/// An external prover, started on first use and kept for the residuals
/// that follow.
pub(crate) struct ExternalProver {
    command: String,
    session: Option<Session>,
    timeout: Duration,
    /// Set once the prover cannot be started, after one warning.
    unavailable: bool,
}

/// A running prover process.
struct Session {
    child: Child,
    /// The prover's output, line by line, read on a thread of its own.
    lines: Receiver<String>,
    stdin: ChildStdin,
}

// ========================================================================
// ExternalProver
// ========================================================================

impl ExternalProver {
    pub(crate) fn new(command: &str, timeout: Duration) -> Result<Self> {
        if command.split_whitespace().next().is_none() {
            bail!("`--prover` needs a command");
        }
        Ok(Self {
            command: command.to_owned(),
            session: None,
            timeout,
            unavailable: false,
        })
    }

    /// The prover's command, for messages.
    pub(crate) fn name(&self) -> &str {
        &self.command
    }

    /// Whether the prover could not be started, so questions go unanswered.
    pub(crate) fn is_unavailable(&self) -> bool {
        self.unavailable
    }

    /// Asks whether some binding breaks `residual`. A prover that cannot be
    /// started is reported once, with a warning, and every question then
    /// has no answer, so the check goes on without it.
    pub(crate) fn prove(&mut self, residual: &Residual) -> Verdict {
        if self.unavailable {
            return Verdict::Unknown(NO_PROVER.to_owned());
        }
        let timeout = self.timeout;
        let session = match self.session() {
            Ok(session) => session,
            Err(error) => {
                eprintln!("warning: {error:#}; checking without a prover");
                self.unavailable = true;
                return Verdict::Unknown(NO_PROVER.to_owned());
            }
        };
        let request = request_json(residual).to_string() + "\n";
        let answer = session.ask(&request, timeout).and_then(|line| {
            read_verdict(&line).map_err(|error| format!("the prover said {error}"))
        });
        match answer {
            Ok(Verdict::Unknown(reason)) => Verdict::Unknown(format!("no answer: {reason}")),
            Ok(verdict) => verdict,
            Err(reason) => {
                self.session = None;
                Verdict::Unknown(format!("no answer: {reason}"))
            }
        }
    }

    fn session(&mut self) -> Result<&mut Session> {
        if self.session.is_none() {
            let session = Session::start(&self.command)
                .wrap_err_with(|| format!("cannot start the prover `{}`", self.command))?;
            self.session = Some(session);
        }
        Ok(self.session.as_mut().expect("started above"))
    }
}

// ========================================================================
// Session
// ========================================================================

impl Session {
    fn start(command: &str) -> Result<Self> {
        let mut words = command.split_whitespace();
        let program = words.next().expect("checked when the prover was made");
        let mut child = Command::new(program)
            .args(words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(|line| line.ok()) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        Ok(Self {
            child,
            lines,
            stdin,
        })
    }

    /// Sends one request line and reads the next non-empty line back.
    fn ask(&mut self, request: &str, timeout: Duration) -> Result<String, String> {
        self.stdin
            .write_all(request.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|error| format!("the prover stopped: {error}"))?;
        loop {
            let line = self
                .lines
                .recv_timeout(timeout)
                .map_err(|error| match error {
                    RecvTimeoutError::Timeout => format!("timed out after {}s", timeout.as_secs()),
                    RecvTimeoutError::Disconnected => "the prover stopped".to_owned(),
                })?;
            if !line.trim().is_empty() {
                return Ok(line);
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// ========================================================================
// Provers
// ========================================================================

/// The prover `--prover` names, if it does.
pub(crate) fn prover_for(
    command: Option<&str>,
    timeout: Duration,
) -> Result<Option<ExternalProver>> {
    command
        .map(|command| ExternalProver::new(command, timeout))
        .transpose()
}

/// A binding as people read it: `PORT = 0, T = 120000000001ns`.
pub(crate) fn describe_binding(binding: &[(String, String)]) -> String {
    if binding.is_empty() {
        return "some binding".to_owned();
    }
    binding
        .iter()
        .map(|(name, value)| format!("{name} = {value}"))
        .collect::<Vec<_>>()
        .join(", ")
}
