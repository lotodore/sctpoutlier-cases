// SPDX-License-Identifier: MIT OR Apache-2.0

//! dcsctp discards the missing message when the receive buffer is almost full:
//! https://github.com/webrtc/dcsctp/pull/188
//!
//! If a message is lost, the receiver keeps the later ones of the stream in its
//! receive buffer until the missing one has been retransmitted.
//!
//! When 90 % of the buffer are occupied, dcsctp discards everything that
//! arrives, even the missing message. But only this one could empty the buffer,
//! so the stream is stuck forever. This happens although the peer never sends
//! more than dcsctp has allowed.
//!
//! The pull request with the fix was not merged yet when this test was written.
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
const TEST_ID: &str = "dcsctp_pr188 f00b4fe8";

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

    // SPEC: hold    diagtool  sctp.data sid=0 size=512 as lost
    //
    // The first message is lost.
    let lost = diagtool.data(0, 0, &filled_up("lost", 512));

    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later1
    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later2
    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later3
    // SPEC: send    diagtool  sctp.data sid=0 size=1152 as later4
    //
    // The later ones wait for it in the buffer. They have 4608 bytes, exactly
    // 90 %. The missing 512 bytes still fit.
    let later1 = diagtool.data(0, 1, &filled_up("later1", 1152));
    diagtool.send(&[&later1])?;
    let later2 = diagtool.data(0, 2, &filled_up("later2", 1152));
    diagtool.send(&[&later2])?;
    let later3 = diagtool.data(0, 3, &filled_up("later3", 1152));
    diagtool.send(&[&later3])?;
    let later4 = diagtool.data(0, 4, &filled_up("later4", 1152));
    diagtool.send(&[&later4])?;

    // SPEC: release diagtool  lost
    // SPEC: observe diagtool  for=2*sctp.rto
    // SPEC: check   testobj   no sctp.message of=lost
    //
    // The missing message arrives. The application should receive it
    // immediately, so twice the RTO is much more than enough. A real sender
    // would retransmit the message in this time, but dcsctp would discard it
    // again.
    diagtool.send(&[&lost])?;
    diagtool.observe_for(2 * RTO, |d| d.was_delivered(&lost.message_text()))?;
    let lost_not_delivered = !diagtool.was_delivered(&lost.message_text());

    // This decides whether the bug was reproduced. This must be true:
    // 1. dcsctp has discarded the missing message, although there was space for
    //    it.
    if lost_not_delivered {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
