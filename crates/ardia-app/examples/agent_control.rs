use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use zeroize::Zeroizing;

#[cfg(unix)]
fn connect(path: &Path) -> std::io::Result<impl Read + Write> {
    std::os::unix::net::UnixStream::connect(path)
}

#[cfg(windows)]
fn connect(path: &Path) -> std::io::Result<impl Read + Write> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
}

fn exchange(stream: &mut BufReader<impl Read + Write>, request: &Value) -> Result<Value> {
    writeln!(stream.get_mut(), "{request}")?;
    stream.get_mut().flush()?;
    let mut line = String::new();
    stream.by_ref().take(1024 * 1024 + 1).read_line(&mut line)?;
    ensure!(line.ends_with('\n'), "Connection closed or reply too large");
    let reply: Value = serde_json::from_str(&line)?;
    ensure!(reply["id"] == request["id"], "Unexpected reply");
    Ok(reply)
}

fn main() -> Result<()> {
    let endpoint = std::env::args_os()
        .nth(1)
        .context("Expected a private test socket path")?;
    let mut input = std::io::stdin().lock();
    let key = {
        let mut seed = Zeroizing::new([0u8; 32]);
        input.read_exact(&mut *seed)?;
        SigningKey::from_bytes(&seed)
    };
    let mut stream = BufReader::new(connect(Path::new(&endpoint))?);
    let start = exchange(
        &mut stream,
        &json!({"id":1,"method":"access.challenge","params":{}}),
    )?;
    let challenge = start["result"]["challenge"]
        .as_str()
        .context("Separate agents requires a compatible browser and approval")?;
    let nonce = challenge
        .strip_prefix("ardia-agent-v1:")
        .context("Unexpected challenge")?;
    ensure!(
        uuid::Uuid::parse_str(nonce)?.to_string() == nonce,
        "Invalid nonce"
    );
    let public = URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes());
    let signature = URL_SAFE_NO_PAD.encode(key.sign(challenge.as_bytes()).to_bytes());
    drop(key);
    let proof = json!({"id":2,"method":"access.identify","params":{"publicKey":public,"signature":signature}});
    let reply = exchange(&mut stream, &proof)?;
    ensure!(
        reply["result"]["publicKey"] == public,
        "Agent verification failed"
    );
    println!("{}", reply["result"]);
    for line in input.lines() {
        let request: Value = serde_json::from_str(&line?)?;
        let reply = exchange(&mut stream, &request)?;
        println!("{reply}");
    }
    Ok(())
}
