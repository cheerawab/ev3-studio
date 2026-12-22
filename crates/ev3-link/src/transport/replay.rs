//! Runs the blocking [`Brick`](crate::Brick) API where nothing may block (WebAssembly in a
//! browser page, where bytes arrive in callbacks).
//!
//! A brick operation is a chain "send a packet, wait for its reply". The caller keeps the list of
//! replies received so far and runs the operation again from its start each time one more arrived:
//! known replies are handed out at once, and at the first unknown one the run ends with
//! [`ReplayTransport::waiting`] set. The packets of the run that were not sent yet are then put on
//! the wire. This works because an operation is a pure function of its arguments, the first
//! message counter and the replies.

use std::time::Duration;

use super::Transport;
use crate::error::{LinkError, Result};

/// Transport that answers from a list of recorded replies.
#[derive(Debug)]
pub struct ReplayTransport<'a> {
    replies: &'a [Option<Vec<u8>>],
    next: usize,
    skip: usize,
    count: usize,
    fresh: Vec<Vec<u8>>,
    waiting: bool,
}

impl<'a> ReplayTransport<'a> {
    /// `replies`: what was received so far, in order (`None` = that wait timed out).
    /// `sent`: how many packets of this operation were put on the wire by earlier runs.
    pub fn new(replies: &'a [Option<Vec<u8>>], sent: usize) -> Self {
        Self { replies, next: 0, skip: sent, count: 0, fresh: Vec::new(), waiting: false }
    }

    /// The operation needs a reply that is not there yet; its result means nothing.
    pub fn waiting(&self) -> bool {
        self.waiting
    }

    /// Packets this run sent for the first time.
    pub fn into_fresh(self) -> Vec<Vec<u8>> {
        self.fresh
    }
}

impl Transport for ReplayTransport<'_> {
    fn send(&mut self, packet: &[u8]) -> Result<()> {
        // after the missing reply the operation only winds down: nothing of that is real
        if self.waiting {
            return Err(LinkError::Timeout);
        }
        if self.count >= self.skip {
            self.fresh.push(packet.to_vec());
        }
        self.count += 1;
        Ok(())
    }

    fn receive(&mut self, _timeout: Duration) -> Result<Vec<u8>> {
        if self.waiting {
            return Err(LinkError::Timeout);
        }
        match self.replies.get(self.next) {
            Some(r) => {
                self.next += 1;
                r.clone().ok_or(LinkError::Timeout)
            }
            None => {
                self.waiting = true;
                Err(LinkError::Timeout)
            }
        }
    }
}
