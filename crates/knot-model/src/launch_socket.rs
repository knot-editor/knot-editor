//! Single-instance launch forwarding: the running Knot owns a local socket
//! that command-line launches send their batch to. The editor serves it and
//! the console launcher forwards to it.
//!
//! One message is one batch: one `file:` URI per line, ended by closing the
//! connection.

use std::io::{BufReader, Read, Write};

use crate::entry::{LaunchBatch, OpenRequest};
pub use interprocess::local_socket::Listener;
use interprocess::local_socket::{ListenerOptions, Name, Stream, prelude::*};

/// The most bytes one batch may carry.
const MAX_MESSAGE_BYTES: u64 = 4 * 1024 * 1024;

#[cfg(unix)]
fn default_name() -> std::io::Result<Name<'static>> {
    use interprocess::local_socket::GenericFilePath;
    let path = directories::ProjectDirs::from("", "", "Knot")
        .map(|dirs| dirs.data_local_dir().join("launch.sock"))
        .ok_or_else(|| std::io::Error::other("no user application-data directory"))?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    path.to_fs_name::<GenericFilePath>()
}

/// Pipe names are machine-global, so the name carries the user.
#[cfg(windows)]
fn default_name() -> std::io::Result<Name<'static>> {
    use interprocess::local_socket::GenericNamespaced;
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!("knot-launch-{user}").to_ns_name::<GenericNamespaced>()
}

/// Send the batch to a running Knot; whether one took it.
pub fn forward(batch: &LaunchBatch) -> bool {
    default_name().is_ok_and(|name| forward_to(name, batch).is_ok())
}

/// Become the listener, replacing a socket file a dead instance left behind.
pub fn bind() -> std::io::Result<Listener> {
    bind_to(default_name()?)
}

fn forward_to(name: Name<'_>, batch: &LaunchBatch) -> std::io::Result<()> {
    let mut stream = Stream::connect(name)?;
    stream.write_all(encode(batch).as_bytes())?;
    stream.flush()
}

fn bind_to(name: Name<'_>) -> std::io::Result<Listener> {
    ListenerOptions::new()
        .name(name)
        .try_overwrite(true)
        .create_sync()
}

fn encode(batch: &LaunchBatch) -> String {
    batch
        .requests()
        .iter()
        .map(|request| format!("{}\n", request.uri()))
        .collect()
}

/// Lines that are not valid requests are dropped with a note.
fn decode(message: &str) -> LaunchBatch {
    LaunchBatch::new(
        message
            .lines()
            .filter(|line| !line.is_empty())
            .filter_map(|line| match OpenRequest::from_url(line) {
                Ok(request) => Some(request),
                Err(error) => {
                    tracing::warn!(target: "knot::launch", "cannot open {line}: {error}");
                    None
                }
            })
            .collect(),
    )
}

fn receive(stream: Stream) -> std::io::Result<LaunchBatch> {
    let mut message = String::new();
    BufReader::new(stream)
        .take(MAX_MESSAGE_BYTES)
        .read_to_string(&mut message)?;
    Ok(decode(&message))
}

/// Deliver every batch a client sends, from a thread that lives as long as
/// the process.
pub fn serve(listener: Listener, deliver: impl Fn(LaunchBatch) + Send + 'static) {
    std::thread::spawn(move || {
        for connection in listener.incoming().filter_map(Result::ok) {
            match receive(connection) {
                Ok(batch) => deliver(batch),
                Err(error) => {
                    tracing::warn!(target: "knot::launch", "launch connection failed: {error}")
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    /// A socket name no other test or Knot uses: a file in `directory` on
    /// Unix, a unique pipe on Windows.
    #[cfg(unix)]
    fn name(directory: &tempfile::TempDir) -> Name<'static> {
        use interprocess::local_socket::GenericFilePath;
        directory
            .path()
            .join("launch.sock")
            .to_fs_name::<GenericFilePath>()
            .unwrap()
    }

    #[cfg(windows)]
    fn name(directory: &tempfile::TempDir) -> Name<'static> {
        use interprocess::local_socket::GenericNamespaced;
        let unique = directory.path().file_name().unwrap().to_string_lossy();
        format!("knot-launch-test-{unique}")
            .to_ns_name::<GenericNamespaced>()
            .unwrap()
    }

    fn batch(uris: &[&str]) -> LaunchBatch {
        LaunchBatch::new(
            uris.iter()
                .map(|uri| OpenRequest::from_url(uri).unwrap())
                .collect(),
        )
    }

    #[test]
    fn a_forwarded_batch_arrives_in_order() {
        let directory = tempfile::tempdir().unwrap();
        let (sender, receiver) = mpsc::channel();
        serve(bind_to(name(&directory)).unwrap(), move |batch| {
            sender.send(batch).unwrap()
        });

        let sent = batch(&["file:///tmp/a%20b.txt", "file:///tmp/dir/"]);
        forward_to(name(&directory), &sent).unwrap();

        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)).unwrap(), sent);
    }

    #[test]
    fn invalid_lines_are_dropped() {
        let decoded = decode("file:///tmp/a.txt\nnot a uri\nhttps://example.com/x\n\n");
        assert_eq!(decoded, batch(&["file:///tmp/a.txt"]));
    }

    #[test]
    fn forwarding_without_a_listener_fails() {
        let directory = tempfile::tempdir().unwrap();
        assert!(forward_to(name(&directory), &batch(&[])).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn a_dead_instances_socket_file_is_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("launch.sock");
        // The standard listener leaves its file behind when dropped.
        drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        assert!(forward_to(name(&directory), &batch(&[])).is_err());

        let (sender, receiver) = mpsc::channel();
        serve(bind_to(name(&directory)).unwrap(), move |batch| {
            sender.send(batch).unwrap()
        });
        let sent = batch(&["file:///tmp/a.txt"]);
        forward_to(name(&directory), &sent).unwrap();
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)).unwrap(), sent);
    }
}
