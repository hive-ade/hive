//! The terminal `hive edit` waits in (38.11). Claude waits behind it with the terminal as programs
//! usually find it, so a Ctrl+C there would signal Claude too, and what is typed meanwhile would be
//! read by Claude afterwards, an Enter among it. So `hive edit` takes the keys while it waits.

use std::future::pending;
use std::io::{self, ErrorKind, Read};

use futures_util::TryFutureExt;
use nix::sys::termios::{
    FlushArg, InputFlags, LocalFlags, SetArg, SpecialCharacterIndices, Termios, tcflush, tcgetattr,
    tcsetattr,
};
use nix::unistd::{getpgrp, tcgetpgrp};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::oneshot;

/// What Ctrl+C types.
const CTRL_C: u8 = 3;

/// The terminal on the standard input, its keys taken: no signals and no echo, until dropped.
pub struct Held {
    before: Termios,
    /// Whether what was typed meanwhile goes with it.
    discard: bool,
}

/// Whether the standard input is this process's terminal, and it is in its foreground: one in the
/// background is stopped when it changes the terminal.
fn ours() -> bool {
    tcgetpgrp(io::stdin()).is_ok_and(|group| group == getpgrp())
}

impl Held {
    /// Takes the terminal; `None` when it is not this process's to take.
    pub fn take() -> Option<Self> {
        let before = ours().then(|| tcgetattr(io::stdin()).ok())??;
        let mut held = before.clone();
        let keys = LocalFlags::ICANON | LocalFlags::ISIG | LocalFlags::IEXTEN;
        (held.local_flags).remove(keys | LocalFlags::ECHO | LocalFlags::ECHONL);
        held.input_flags.remove(InputFlags::IXON);
        held.control_chars[SpecialCharacterIndices::VMIN as usize] = 1;
        held.control_chars[SpecialCharacterIndices::VTIME as usize] = 0;
        tcsetattr(io::stdin(), SetArg::TCSANOW, &held).ok()?;
        let discard = false;
        Some(Self { before, discard })
    }

    /// Reads the keys and throws them away; returns once one is Ctrl+C.
    pub async fn ctrl_c(&mut self) {
        self.discard = true;
        let (tell, told) = oneshot::channel();
        // A thread of its own, which nothing waits for: its read lasts until this process ends.
        // Without one no key ends the wait; a panic would leave the terminal's keys taken.
        let _ = std::thread::Builder::new().spawn(move || {
            if ctrl_c_among(io::stdin().lock()) {
                let _ = tell.send(());
            }
        });
        // Without a Ctrl+C, never.
        let _ = told.or_else(|_| pending::<Result<(), ()>>()).await;
    }
}

impl Drop for Held {
    /// Gives the terminal back as it was. Once Claude died it is its shell's again, which has set it.
    fn drop(&mut self) {
        let _ = ours().then(|| {
            // Without waiting for the output to be read, which might never happen.
            let _ = tcsetattr(io::stdin(), SetArg::TCSANOW, &self.before);
            (self.discard).then(|| tcflush(io::stdin(), FlushArg::TCIFLUSH))
        });
    }
}

/// Reads `keys` until a Ctrl+C is among them; `false` when they end first.
fn ctrl_c_among(mut keys: impl Read) -> bool {
    let mut read = [0; 256];
    loop {
        match keys.read(&mut read) {
            Ok(len) if read[..len].contains(&CTRL_C) => return true,
            Ok(1..) => {}
            Err(err) if err.kind() == ErrorKind::Interrupted => {}
            _ => return false,
        }
    }
}

/// What returns once this process is asked to end, by a signal that would end it with the terminal
/// still taken. They are heard from now on.
pub fn ending() -> io::Result<impl Future<Output = ()>> {
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let mut hangup = signal(SignalKind::hangup())?;
    let mut quit = signal(SignalKind::quit())?;
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
            _ = hangup.recv() => {}
            _ = quit.recv() => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys read in these pieces, then the error `end`.
    struct Keys(Vec<&'static [u8]>, ErrorKind);

    impl Read for Keys {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Err(self.1.into());
            }
            match self.0.remove(0) {
                b"interrupted" => Err(ErrorKind::Interrupted.into()),
                mut piece => piece.read(out),
            }
        }
    }

    #[test]
    fn ctrl_c_is_found_among_the_keys() {
        let among = |pieces: Vec<&'static [u8]>| ctrl_c_among(Keys(pieces, ErrorKind::Other));
        assert!(among(vec![b"\x03"]));
        assert!(among(vec![b"yes\r", b"interrupted", b"a\x03b"]));
        assert!(!among(vec![b"yes\r"]));
        // The end, which a terminal that is gone gives for ever.
        assert!(!among(vec![b"yes\r", b"", b"\x03"]));
    }
}
