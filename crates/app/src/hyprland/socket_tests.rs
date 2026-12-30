use super::*;
use std::net::Shutdown;
use std::sync::mpsc;

#[test]
fn a_full_accept_queue_cannot_block_launch() {
    let dir = tempfile::tempdir().unwrap();
    for name in [".socket.sock", ".socket2.sock"] {
        let path = dir.path().join(name);
        let listener = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        listener.bind(&SockAddr::unix(&path).unwrap()).unwrap();
        listener.listen(0).unwrap();
        let _queued = UnixStream::connect(&path).unwrap();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || send.send(open(&path).is_err()).unwrap());
        assert!(receive.recv_timeout(Duration::from_secs(30)).unwrap());
    }
}

#[test]
fn only_a_complete_bounded_ok_reply_accepts_the_rule() {
    let start = Instant::now();
    let mut oversized = vec![b' '; ANSWER_LIMIT + 1];
    oversized[..2].copy_from_slice(b"ok");
    for (reply, accepted) in [
        (b"ok\n".as_slice(), true),
        (b"okay", false),
        (b"ok\0", false),
        (b"\xff", false),
        (&oversized[..ANSWER_LIMIT], true),
        (&oversized, false),
    ] {
        let (reader, mut writer) = UnixStream::pair().unwrap();
        writer.write_all(reply).unwrap();
        writer.shutdown(Shutdown::Write).unwrap();
        assert_eq!(read_answer(&reader, || start).unwrap(), accepted);
    }
    let (reader, mut writer) = UnixStream::pair().unwrap();
    writer.write_all(b"o").unwrap();
    let mut ticks = [start, start, start + IPC_TIMEOUT].into_iter();
    let error = read_answer(&reader, || ticks.next().unwrap()).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
}

#[test]
fn only_complete_reload_events_trigger_a_request_across_every_buffer_split() {
    let mut events = b"activewindow>>editor,notes\nconfigreloaded>>junk\n".to_vec();
    events.extend(vec![b'x'; 65536]);
    events.extend_from_slice(
        b"configreloaded>>\nconfigreloaded>>\nconfigreloaded>>\nconfigreloaded>>",
    );
    for size in 1..=RELOAD.len() + 1 {
        let mut reloads = 0;
        watch(BufReader::with_capacity(size, events.as_slice()), || {
            reloads += 1
        })
        .unwrap();
        assert_eq!(reloads, 2, "buffer size {size}");
    }
}
