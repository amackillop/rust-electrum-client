// SPDX-License-Identifier: MIT OR Apache-2.0

//! The deadline of the [`Client`](crate::Client) call running on this thread
//!
//! The call reaches [`RawClient`](crate::raw_client::RawClient) through [`ElectrumApi`], whose
//! methods take no deadline, so it travels with the thread that makes the call, and covers the
//! handshake of a connection the call opens to retry.
//!
//! [`ElectrumApi`]: crate::ElectrumApi

use std::cell::Cell;
use std::fmt;
use std::io;
use std::time::Instant;

thread_local! {
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Makes `deadline` this thread's until the guard drops, which restores the one before.
pub(crate) fn enter(deadline: Option<Instant>) -> Restore {
    Restore(DEADLINE.with(|current| current.replace(deadline)))
}

#[must_use]
pub(crate) struct Restore(Option<Instant>);

impl Drop for Restore {
    fn drop(&mut self) {
        DEADLINE.with(|deadline| deadline.set(self.0));
    }
}

/// This thread's deadline, if it is making a call that has one.
pub(crate) fn current() -> Option<Instant> {
    DEADLINE.with(Cell::get)
}

/// The error of a read or a wait that the deadline cut short.
pub(crate) fn passed() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, Passed)
}

/// Whether `error` is [`passed`]'s.
pub(crate) fn is_passed(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Passed>())
}

#[derive(Debug)]
struct Passed;

impl fmt::Display for Passed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("call deadline passed")
    }
}

impl std::error::Error for Passed {}

/// Fails every read that would wait on the stream once the deadline has passed.
pub(crate) struct Deadlined<'r, R> {
    pub(crate) inner: &'r mut io::BufReader<R>,
    pub(crate) deadline: Option<Instant>,
}

impl<R> Deadlined<'_, R> {
    fn check(&self) -> io::Result<()> {
        match self.deadline {
            Some(deadline) if self.inner.buffer().is_empty() && Instant::now() >= deadline => {
                Err(passed())
            }
            _ => Ok(()),
        }
    }
}

impl<R: io::Read> io::Read for Deadlined<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.check()?;
        self.inner.read(buf)
    }
}

impl<R: io::Read> io::BufRead for Deadlined<'_, R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.check()?;
        self.inner.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.inner.consume(amount)
    }
}
