use std::ffi::OsStr;
use std::io::{Error, ErrorKind};

pub(super) fn ask(_signature: &OsStr, _request: &str) -> std::io::Result<String> {
    Err(Error::from(ErrorKind::Unsupported))
}

pub(super) fn on_config_reload(_signature: &OsStr, _reloaded: fn(&OsStr)) -> std::io::Result<()> {
    Err(Error::from(ErrorKind::Unsupported))
}
