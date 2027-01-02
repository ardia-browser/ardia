pub(crate) struct PrivateBus {
    daemon: std::process::Child,
    pub(crate) address: String,
    _config: tempfile::NamedTempFile,
}

impl PrivateBus {
    pub(crate) fn start() -> Self {
        use std::io::{BufRead, Write};
        let mut config = tempfile::NamedTempFile::new().expect("bus config temp file");
        config
            .write_all(
                br#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
            )
            .expect("write private bus config");
        let mut daemon = std::process::Command::new("dbus-daemon")
            .args([
                &format!("--config-file={}", config.path().display()),
                "--nofork",
                "--print-address=1",
            ])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("dbus-daemon starts a private bus for this test");
        let mut address = String::new();
        std::io::BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .expect("the private bus prints its address");
        Self {
            daemon,
            address: address.trim().to_owned(),
            _config: config,
        }
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}
