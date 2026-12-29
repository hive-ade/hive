//! The frames between the service and this process (spike §4.5,
//! `hive_protocol::plugin::host`): the service's calls come in on `input`, one at a time, and
//! each is answered on `output`; a host call of the plugin's goes out and waits for its answer
//! there. Input that is not a frame of the protocol, or an answer to no host call, ends the
//! process: the service then counts it as a crash.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex, PoisonError};

use bytes::BytesMut;
use hive_protocol::plugin::host::{Answer, FromPlugin, ToPlugin, frame, message};
use hive_protocol::{Frame, FrameCodec};
use serde_json::Value as Json;
use tokio_util::codec::{Decoder, Encoder};

use crate::runtime::{Host, Instance, Runtime, Shared};

/// The service, at the other end of the frames. Not generic: coverage counts each copy of a
/// generic function on its own, and none of them runs every line.
pub struct Link {
    input: Box<dyn Read + Send>,
    output: Box<dyn Write + Send>,
    buf: BytesMut,
    /// The number of the last host call.
    last: u64,
    /// Why the frames broke, once they did.
    broken: Option<String>,
}

impl Link {
    pub fn new(input: impl Read + Send + 'static, output: impl Write + Send + 'static) -> Self {
        Self {
            input: Box::new(input),
            output: Box::new(output),
            buf: BytesMut::new(),
            last: 0,
            broken: None,
        }
    }

    /// Its output alone, for `fetch`, which speaks no frames.
    pub fn into_output(self) -> Box<dyn Write + Send> {
        self.output
    }

    /// The next frame; `None` at the end of the input between frames.
    fn read(&mut self) -> io::Result<Option<Frame>> {
        let mut chunk = [0; 8192];
        loop {
            if let Some(frame) = FrameCodec.decode(&mut self.buf).map_err(io::Error::other)? {
                return Ok(Some(frame));
            }
            let n = self.input.read(&mut chunk)?;
            if n == 0 {
                return match self.buf.is_empty() {
                    true => Ok(None),
                    false => Err(io::Error::other("the input ended inside a frame")),
                };
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }

    /// The next message of the service; `None` at the end of the input.
    fn next(&mut self) -> io::Result<Option<ToPlugin>> {
        match self.read()? {
            Some(frame) => message(&frame).map(Some).map_err(io::Error::other),
            None => Ok(None),
        }
    }

    /// Sends `message`; one too large for a frame is the error.
    fn send(&mut self, message: &FromPlugin) -> io::Result<()> {
        let mut out = BytesMut::new();
        FrameCodec
            .encode(frame(message), &mut out)
            .map_err(io::Error::other)?;
        self.output.write_all(&out)?;
        self.output.flush()
    }

    /// Asks the service `call`, then waits for its answer.
    fn ask(&mut self, call: &str, args: Json) -> io::Result<Answer> {
        self.last += 1;
        let id = self.last;
        let call = call.to_owned();
        self.send(&FromPlugin::Host { id, call, args })?;
        match self.next()? {
            Some(ToPlugin::Result {
                id: answered,
                answer,
            }) if answered == id => Ok(answer),
            Some(_) => Err(io::Error::other("the service did not answer the host call")),
            None => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

impl Host for Link {
    /// Once the frames broke, the guest traps and [`serve`] ends: it never calls again.
    fn call(&mut self, call: &str, args: Json) -> Result<Answer, String> {
        self.ask(call, args).map_err(|e| {
            let why = format!("the frames broke: {e}");
            self.broken = Some(why.clone());
            why
        })
    }
}

/// Serves `runtime`'s plugin to the service at `link` until its input ends (`Ok`) or the frames
/// break (`Err`, why). An instance that trapped or ran out of time is replaced before the next
/// call; one that cannot start answers that call with why.
pub fn serve(runtime: &Runtime, link: Link) -> Result<(), String> {
    let link = Arc::new(Mutex::new(link));
    let host: Shared = link.clone();
    let lock = || link.lock().unwrap_or_else(PoisonError::into_inner);
    let mut instance: Option<Instance> = None;
    loop {
        let next = lock()
            .next()
            .map_err(|e| format!("the frames broke: {e}"))?;
        let (id, call, network) = match next {
            Some(ToPlugin::Call { id, call, network }) => (id, call, network),
            Some(ToPlugin::Result { id, .. }) => {
                return Err(format!("an answer to no host call ({id})"));
            }
            None => return Ok(()),
        };
        let started = match instance.take() {
            Some(running) => Ok(running),
            None => runtime.instance(host.clone()),
        };
        let answer = match started {
            Ok(running) => {
                let running = instance.insert(running);
                running.grant(network);
                running.call(&call)
            }
            Err(why) => Answer::Trap(why),
        };
        if let Some(why) = lock().broken.clone() {
            return Err(why);
        }
        if matches!(answer, Answer::Trap(_) | Answer::Timeout(_)) {
            instance = None;
        }
        let mut link = lock();
        let result = FromPlugin::Result { id, answer };
        if let Err(e) = link.send(&result) {
            // Too large for a frame: the plugin's answer, never the service, is at fault.
            let answer = Answer::Error(format!("its answer could not be sent: {e}"));
            link.send(&FromPlugin::Result { id, answer })
                .map_err(|e| format!("the frames broke: {e}"))?;
        }
    }
}

#[cfg(test)]
mod tests;
