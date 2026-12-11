use serde_json::{Map, Value, json};

pub const DEVTOOLS_ENDPOINT: &str = "control.devtoolsEndpoint";
pub const DEVTOOLS_ENDPOINT_CALL: &str = "ac_cli_devtools_endpoint";
pub const DEVTOOLS_REVOKE_CALL: &str = "ac_cli_token_revoke";
pub const SERVER_OFF: &str = "The DevTools token connection isn't running.";
pub const UNREADABLE: &str = "Ardia couldn't read the DevTools token.";
pub const STALE: &str = "The DevTools token connection restarted while Ardia read it; ask again.";
pub const LEFT: &str = "The connection closed before the token was ready.";
#[cfg(not(windows))]
const MAX_TOKEN_FILE: u64 = 64 * 1024;

pub fn endpoint_from_engine(
    reply: &Value,
    expected_grant: Option<&str>,
) -> Result<Value, &'static str> {
    let port = whole(reply.get("port")).filter(|p| (1..=65535).contains(p));
    let generation = whole(reply.get("generation")).filter(|g| *g > 0);
    let (Some(port), Some(generation)) = (port, generation) else {
        return Err(SERVER_OFF);
    };
    if let Some(expected) = expected_grant
        && reply.get("grant").and_then(Value::as_str) != Some(expected)
    {
        return Err(UNREADABLE);
    }
    let token = reply
        .get("token")
        .and_then(Value::as_str)
        .filter(|t| is_token(t))
        .ok_or(UNREADABLE)?;
    Ok(json!({ "port": port, "generation": generation, "token": token }))
}

pub fn endpoint_args(scope: &crate::control_doorbell::TokenScope) -> Value {
    match scope {
        crate::control_doorbell::TokenScope::Server => json!({}),
        crate::control_doorbell::TokenScope::Grant { id, until } => {
            json!({ "grant": id, "until": until })
        }
    }
}

pub fn endpoint_from_status(status: &Value, pid: u32) -> Result<Value, &'static str> {
    let port = whole(status.get("port")).filter(|p| (1..=65535).contains(p));
    let generation = whole(status.get("generation")).filter(|g| *g > 0);
    let on = status.get("state").and_then(Value::as_str) == Some("on");
    let (true, Some(port), Some(generation)) = (on, port, generation) else {
        return Err(SERVER_OFF);
    };
    let file = status
        .get("file")
        .and_then(Value::as_str)
        .filter(|path| path.starts_with('/'))
        .and_then(own_file)
        .ok_or(UNREADABLE)?;
    if whole(file.get("port")) != Some(port)
        || whole(file.get("generation")) != Some(generation)
        || whole(file.get("pid")) != Some(i64::from(pid))
    {
        return Err(STALE);
    }
    let token = file
        .get("token")
        .and_then(Value::as_str)
        .filter(|t| is_token(t))
        .ok_or(UNREADABLE)?;
    Ok(json!({ "port": port, "generation": generation, "token": token }))
}

fn whole(value: Option<&Value>) -> Option<i64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number == number.trunc() && number.abs() < 1e15).then_some(number as i64)
}

pub fn is_token(text: &str) -> bool {
    (16..=256).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(unix)]
fn own_file(path: &str) -> Option<Map<String, Value>> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    let me = unsafe { libc::getuid() };
    if !meta.is_file()
        || meta.uid() != me
        || meta.mode() & 0o077 != 0
        || meta.len() == 0
        || meta.len() > MAX_TOKEN_FILE
    {
        return None;
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    file.take(MAX_TOKEN_FILE + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_TOKEN_FILE {
        return None;
    }
    serde_json::from_slice::<Value>(&bytes)
        .ok()?
        .as_object()
        .cloned()
}

#[cfg(not(unix))]
fn own_file(_: &str) -> Option<Map<String, Value>> {
    None
}
