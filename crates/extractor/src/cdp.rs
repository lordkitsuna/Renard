//! A minimal DevTools (CDP) client for the Chromium the attestor and the
//! session keeper start: numbered commands, flattened sessions, and a
//! queue for the events that arrive while a command waits.
//!
//! The transport is Chromium's `--remote-debugging-pipe` (decisions-f):
//! Chromium reads commands from its file descriptor 3 and writes answers
//! and events to its descriptor 4, each message one JSON text ended by a
//! NUL byte. Unlike a DevTools port, a pipe is open only to the process
//! that started the browser: no other local user can connect and read the
//! cookies of the sessions it holds.

use std::collections::VecDeque;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use crate::attestor::AttestError;

/// How long one command may wait for its answer. A browser that does not
/// answer in this time is taken as hung: the connection is marked broken
/// and its owner replaces the browser.
pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(30);

/// The byte that ends every message on the pipe.
const FRAME_END: u8 = 0;

/// The reading end of the connection.
type Reader = BufReader<Box<dyn AsyncRead + Send + Unpin>>;
/// The writing end of the connection.
type Writer = Box<dyn AsyncWrite + Send + Unpin>;

/// One DevTools connection to a browser target.
pub(crate) struct Cdp {
    reader: Reader,
    writer: Writer,
    next_id: u64,
    events: VecDeque<Value>,
    call_timeout: Duration,
    /// Set when a command timed out or the connection failed: a message
    /// may have been cut in half, so nothing more is sent or read.
    broken: bool,
}

impl Cdp {
    /// A client that reads Chromium's messages from `reader` (its
    /// descriptor 4) and writes commands to `writer` (its descriptor 3).
    pub(crate) fn new(
        reader: Box<dyn AsyncRead + Send + Unpin>,
        writer: Box<dyn AsyncWrite + Send + Unpin>,
    ) -> Self {
        Self {
            reader: BufReader::new(reader),
            writer,
            next_id: 0,
            events: VecDeque::new(),
            call_timeout: CALL_TIMEOUT,
            broken: false,
        }
    }

    /// The same client with another per-command timeout (tests).
    #[cfg(test)]
    pub(crate) fn with_call_timeout(mut self, call_timeout: Duration) -> Self {
        self.call_timeout = call_timeout;
        self
    }

    /// Whether the connection is unusable (a command timed out, or the
    /// pipe failed or closed): the browser behind it must be replaced.
    pub(crate) fn is_broken(&self) -> bool {
        self.broken
    }

    /// Forgets the queued events (a caller that never reads them, like the
    /// session keeper, keeps the queue from growing).
    pub(crate) fn drop_events(&mut self) {
        self.events.clear();
    }

    /// Sends one command and returns its `result`; events read meanwhile
    /// are queued for [`Cdp::next_event`]. Without an answer within the
    /// call timeout (30 s) the command fails with
    /// [`AttestError::DevtoolsTimeout`] and the connection is broken.
    pub(crate) async fn call(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, AttestError> {
        if self.broken {
            return Err(AttestError::Devtools("the connection is broken".to_owned()));
        }
        let call_timeout = self.call_timeout;
        let result = match tokio::time::timeout(
            call_timeout,
            self.exchange(session, method, params),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(AttestError::DevtoolsTimeout(method.to_owned())),
        };
        if matches!(result, Err(AttestError::DevtoolsTimeout(_))) {
            self.broken = true;
        }
        result
    }

    /// One command and the wait for its answer, without a time limit.
    async fn exchange(
        &mut self,
        session: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, AttestError> {
        self.next_id += 1;
        let id = self.next_id;
        let mut command = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            command["sessionId"] = json!(session);
        }
        if let Err(error) = write_frame(&mut self.writer, &command.to_string()).await {
            self.broken = true;
            return Err(AttestError::Devtools(error.to_string()));
        }
        loop {
            let message = self.read().await?;
            if message["id"] == id {
                if let Some(error) = message.get("error") {
                    return Err(AttestError::Devtools(format!("{method}: {error}")));
                }
                return Ok(message["result"].clone());
            }
            if message.get("method").is_some() {
                self.events.push_back(message);
            }
        }
    }

    /// The next event: a queued one first, else the next message read.
    /// No time limit of its own: the attestor bounds its whole run.
    pub(crate) async fn next_event(&mut self) -> Result<Value, AttestError> {
        if let Some(event) = self.events.pop_front() {
            return Ok(event);
        }
        if self.broken {
            return Err(AttestError::Devtools("the connection is broken".to_owned()));
        }
        loop {
            let message = self.read().await?;
            if message.get("method").is_some() {
                return Ok(message);
            }
        }
    }

    /// The next JSON message.
    async fn read(&mut self) -> Result<Value, AttestError> {
        let frame = match read_frame(&mut self.reader).await {
            Ok(Some(frame)) => frame,
            Ok(None) => {
                self.broken = true;
                return Err(AttestError::Devtools("connection closed".to_owned()));
            }
            Err(error) => {
                self.broken = true;
                return Err(AttestError::Devtools(error.to_string()));
            }
        };
        serde_json::from_slice(&frame).map_err(|error| AttestError::Devtools(error.to_string()))
    }
}

/// Writes one message: its JSON text, then the NUL byte that ends it.
pub(crate) async fn write_frame<W>(writer: &mut W, message: &str) -> std::io::Result<()>
where
    W: AsyncWrite + Unpin + ?Sized,
{
    let mut frame = Vec::with_capacity(message.len() + 1);
    frame.extend_from_slice(message.as_bytes());
    frame.push(FRAME_END);
    writer.write_all(&frame).await?;
    writer.flush().await
}

/// Reads one message up to its NUL byte, which is not returned. `None`
/// when the pipe closed between messages; a pipe that closes inside a
/// message is an error.
pub(crate) async fn read_frame<R>(reader: &mut R) -> std::io::Result<Option<Vec<u8>>>
where
    R: AsyncBufReadExt + Unpin + ?Sized,
{
    let mut frame = Vec::new();
    let read = reader.read_until(FRAME_END, &mut frame).await?;
    if read == 0 {
        return Ok(None);
    }
    if frame.pop() != Some(FRAME_END) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "the pipe closed inside a message",
        ));
    }
    Ok(Some(frame))
}

#[cfg(test)]
#[path = "cdp_tests.rs"]
mod cdp_tests;
