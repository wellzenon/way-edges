use niri_ipc::{socket::SOCKET_PATH_ENV, Reply, Window, WindowLayout, Workspace};
use serde::Deserialize;
use serde_jsonrc::Value;
use tokio::{
    io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
};

#[derive(Deserialize, Debug, Clone)]
pub enum Event {
    WorkspacesChanged {
        workspaces: Vec<Workspace>,
    },
    WorkspaceActivated {
        #[allow(dead_code)]
        id: u64,
        #[allow(dead_code)]
        focused: bool,
    },
    WorkspaceActiveWindowChanged {
        workspace_id: u64,
        active_window_id: Option<u64>,
    },
    WindowsChanged {
        windows: Vec<Window>,
    },
    WindowOpenedOrChanged {
        window: Window,
    },
    WindowClosed {
        id: u64,
    },
    WindowFocusChanged {
        id: Option<u64>,
    },
    WindowLayoutsChanged {
        changes: Vec<(u64, WindowLayout)>,
        #[serde(flatten)]
        _payload: Option<Value>,
    },
    WindowUrgencyChanged {
        id: u64,
        #[serde(rename = "urgent")]
        is_urgent: bool,
    },
}

pub struct Connection(UnixStream);
impl Connection {
    pub async fn make_connection() -> io::Result<Connection> {
        let socket_path = std::env::var_os(SOCKET_PATH_ENV).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{SOCKET_PATH_ENV} is not set, are you running this within niri?"),
            )
        })?;
        let s = UnixStream::connect(socket_path).await?;
        Ok(Self(s))
    }
    #[allow(clippy::wrong_self_convention)]
    pub async fn to_listener(mut self) -> io::Result<Listener> {
        self.push_request(niri_ipc::Request::EventStream)
            .await?
            .expect("Failed to open event stream");

        let reader = BufReader::new(self.0);

        Ok(Listener(reader))
    }
    pub async fn push_request(&mut self, req: niri_ipc::Request) -> io::Result<Reply> {
        let mut buf = serde_jsonrc::to_string(&req)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        buf.push('\n');
        self.0.write_all(buf.as_bytes()).await?;

        buf.clear();
        let mut reader = BufReader::new(&mut self.0);
        if reader.read_line(&mut buf).await? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Niri IPC socket closed",
            ));
        }

        serde_jsonrc::from_str(buf.as_str())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

pub struct Listener(BufReader<UnixStream>);
impl Listener {
    pub async fn next_event(&mut self, buf: &mut String) -> io::Result<Option<Event>> {
        if self.0.read_line(buf).await? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Niri event stream closed",
            ));
        }
        log::debug!("Received niri event: {buf}");
        Ok(serde_jsonrc::from_str(buf).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closed_event_stream_returns_eof() {
        let (stream, peer) = UnixStream::pair().unwrap();
        let mut listener = Listener(BufReader::new(stream));
        drop(peer);
        let err = listener.next_event(&mut String::new()).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[tokio::test]
    async fn push_request_returns_eof_when_socket_closes() {
        let (stream, peer) = UnixStream::pair().unwrap();
        let mut conn = Connection(stream);
        let server = tokio::spawn(async move {
            let mut reader = BufReader::new(peer);
            let mut line = String::new();
            let _ = reader.read_line(&mut line).await;
        });

        let err = conn
            .push_request(niri_ipc::Request::Workspaces)
            .await
            .unwrap_err();
        server.await.unwrap();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[tokio::test]
    async fn push_request_returns_invalid_data_on_malformed_json() {
        let (stream, peer) = UnixStream::pair().unwrap();
        let mut conn = Connection(stream);
        let server = tokio::spawn(async move {
            let mut reader = BufReader::new(peer);
            let mut line = String::new();
            let _ = reader.read_line(&mut line).await;
            let _ = reader.get_mut().write_all(b"not-json\n").await;
        });

        let err = conn
            .push_request(niri_ipc::Request::Workspaces)
            .await
            .unwrap_err();
        server.await.unwrap();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}
