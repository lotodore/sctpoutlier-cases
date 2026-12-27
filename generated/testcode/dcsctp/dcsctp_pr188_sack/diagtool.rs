// SPDX-License-Identifier: MIT OR Apache-2.0

//! dcsctp discards a message without an answer when the receive buffer is
//! almost full:
//! https://github.com/webrtc/dcsctp/pull/188
//!
//! If a receiver has no space left and discards a message, it has to send an
//! acknowledgement (SACK) immediately (RFC 9260, section 6.2). The SACK does
//! not contain this message, but it tells the sender what has arrived and how
//! much space is left.
//!
//! When 90 % of the receive buffer are occupied, dcsctp discards messages
//! without this SACK. For the sender, this looks as if the network had lost the
//! message or the SACK.
//!
//! This is the smaller part of the pull request. The test "dcsctp_pr188" shows
//! the other one, a stream that is stuck forever. The pull request was not
//! merged yet when this test was written.
//!
//! This program, the diagtool, sends the SCTP packets and decides whether the
//! bug was reproduced. Start it first, then the testobject.
//!
//! Generated from a test specification. Its lines are quoted with "SPEC:", the
//! text below explains them.

#![forbid(unsafe_code)]

mod diagtool_base;
use diagtool_base::{Diagtool, Outcome, filled_up};
use std::process::ExitCode;
use std::time::Duration;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "dcsctp_pr188_sack 6d56cd71";

/// Retransmission timeout (RTO) of the testobject.
const RTO: Duration = Duration::from_millis(500);

/// Runs the test below and prints its result.
fn main() -> ExitCode {
    println!("sctpoutlier, Copyright (c) 2026 Lothar May, written with Claude Opus 5.6");
    diagtool_base::run(TEST_ID, test)
}

/// The test, step by step.
fn test(diagtool: &mut Diagtool) -> Result<Outcome, String> {
    // SPEC: setup   diagtool  sctp.init streams=1
    // SPEC: connect diagtool
    diagtool.connect(1)?;

    // SPEC: hold    diagtool  sctp.data sid=0 size=100 as lost
    //
    // The first message is lost.
    let lost = diagtool.data(0, 0, &filled_up("lost", 100));

    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later1
    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later2
    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later3
    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later4
    //
    // The later ones wait for it in the buffer. They have 4608 bytes, exactly
    // 90 %.
    let later1 = diagtool.data(0, 1, &filled_up("later1", 1152));
    diagtool.send(&[&later1])?;
    let later2 = diagtool.data(0, 2, &filled_up("later2", 1152));
    diagtool.send(&[&later2])?;
    let later3 = diagtool.data(0, 3, &filled_up("later3", 1152));
    diagtool.send(&[&later3])?;
    let later4 = diagtool.data(0, 4, &filled_up("later4", 1152));
    diagtool.send(&[&later4])?;

    // SPEC: wait    diagtool  sctp.sack of=later4
    //
    // All of them have been acknowledged. Otherwise, a late SACK for one of
    // them would look like the answer to the next message.
    diagtool.wait_sack_of(later4.tsn())?;

    // SPEC: send    diagtool  sctp.data sid=0 size=400 as later5
    //
    // One more message. A real sender would have sent it before the SACK for
    // the previous one arrived, which says that there is no space left. Until
    // then, it only knows the 5120 bytes from the beginning, and all messages
    // together have 5108.
    let later5 = diagtool.data(0, 5, &filled_up("later5", 400));
    diagtool.send(&[&later5])?;

    // SPEC: observe diagtool  for=2*sctp.rto
    // SPEC: check   diagtool  no sctp.sack
    //
    // The SACK should come immediately, no matter whether the message is
    // accepted or discarded. So twice the RTO is much more than enough, and
    // also longer than the 500 ms by which a SACK may be delayed in other
    // situations.
    diagtool.observe_for(2 * RTO, |d| d.was_answered_with_sack())?;
    let later5_not_answered = !diagtool.was_answered_with_sack();

    // SPEC: release diagtool  lost
    //
    // The lost message arrives after all. This has no influence on the result.
    diagtool.send(&[&lost])?;

    // This decides whether the bug was reproduced. This must be true:
    // 1. dcsctp has discarded the last message without an answer.
    if later5_not_answered {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
