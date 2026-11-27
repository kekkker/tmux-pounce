//! Unix socket through which `send-input` delivers key presses to `start`.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

pub struct InputSocket {
    listener: UnixListener,
    path: PathBuf,
}

impl InputSocket {
    pub fn bind(path: &Path) -> io::Result<InputSocket> {
        let _ = std::fs::remove_file(path);
        Ok(InputSocket {
            listener: UnixListener::bind(path)?,
            path: path.to_owned(),
        })
    }

    /// Blocks until the next message arrives.
    pub fn next_message(&self) -> io::Result<String> {
        let (stream, _) = self.listener.accept()?;
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line)?;
        Ok(line.trim_end_matches('\n').to_owned())
    }
}

impl Drop for InputSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn send_message(path: &Path, message: &str) -> io::Result<()> {
    let mut stream = UnixStream::connect(path)?;
    stream.write_all(format!("{message}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivers_messages_in_order() {
        let dir = std::env::temp_dir().join(format!("fingers-socket-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fingers.sock");
        let socket = InputSocket::bind(&path).unwrap();

        send_message(&path, "hint:a:main").unwrap();
        assert_eq!(socket.next_message().unwrap(), "hint:a:main");
        send_message(&path, "exit").unwrap();
        assert_eq!(socket.next_message().unwrap(), "exit");

        drop(socket);
        assert!(!path.exists());
        std::fs::remove_dir(&dir).unwrap();
    }
}
