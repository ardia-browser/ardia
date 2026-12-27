use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::epoch::EngineEpoch;

#[cfg_attr(unix, path = "process/unix.rs")]
#[cfg_attr(windows, path = "process/windows.rs")]
mod platform;

pub use platform::engine_side_channel;

pub const EPOCH_ENV: &str = "ARDIA_ENGINE_EPOCH";
pub const COMMAND_BUFFER_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug)]
pub struct EngineLaunch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub envs: Vec<(OsString, OsString)>,
}

impl EngineLaunch {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            envs: Vec::new(),
        }
    }
}

pub struct EngineChannel {
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
}

pub struct EngineProcess {
    child: Child,
    reaped: bool,
    torn_down: bool,
    tree: platform::Tree,
}

impl EngineProcess {
    pub fn spawn(
        launch: &EngineLaunch,
        epoch: EngineEpoch,
    ) -> io::Result<(EngineProcess, EngineChannel)> {
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.args)
            .envs(launch.envs.iter().map(|(key, value)| (key, value)))
            .env(EPOCH_ENV, epoch.get().to_string())
            .stderr(Stdio::inherit());
        let (child, tree, channel) = platform::spawn(command)?;
        let process = EngineProcess {
            child,
            reaped: false,
            torn_down: false,
            tree,
        };
        Ok((process, channel))
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn has_exited(&mut self) -> io::Result<bool> {
        if self.reaped {
            return Ok(true);
        }
        let exited = self.child.try_wait()?.is_some();
        self.reaped = exited;
        Ok(exited)
    }

    pub fn kill_tree(&mut self) -> io::Result<()> {
        if self.torn_down {
            return Ok(());
        }
        let signalled = self.tree.signal(&mut self.child, self.reaped);
        self.torn_down = true;
        if !self.reaped {
            self.child.wait()?;
            self.reaped = true;
        }
        signalled
    }
}

impl Drop for EngineProcess {
    fn drop(&mut self) {
        if let Err(error) = self.kill_tree() {
            log::warn!(
                "engine ipc: tearing down engine process {} failed: {error}",
                self.child.id()
            );
        }
    }
}
