// SPDX-License-Identifier: MIT OR Apache-2.0

//! usrsctp stops sending although its peer acknowledges everything:
//! https://github.com/sctplab/usrsctp/issues/788
//!
//! usrsctp counts how often its retransmission timer expires. After six times
//! in a row it considers the path to its peer inactive. An acknowledgement only
//! resets this counter if it is for a message that was not retransmitted.
//!
//! In this test, every message is acknowledged, but only after its first
//! retransmission. After six messages, usrsctp does not send anything new over
//! the path, although it is the only one, nothing is outstanding and the peer
//! has just answered. This lasts until usrsctp checks the path with a
//! HEARTBEAT. With the default settings, this took between 20 and 60 seconds in
//! a few runs.
//!
//! This is an observation, not a confirmed bug. According to RFC 9260, section
//! 8.2, an acknowledgement should reset the counter. After a retransmission,
//! the sender may choose not to do so, but the reason given only applies to a
//! peer with several addresses: it can be unclear which path has worked. Here,
//! there is only one. The RFC leaves open what happens if all paths are
//! inactive.
//!
//! This program, the diagtool, sends the SCTP packets and decides whether the
//! bug was reproduced. Start it first, then the testobject.
//!
//! Generated from a test specification. Its lines are quoted with "SPEC:", the
//! text below explains them.

#![forbid(unsafe_code)]

mod diagtool_base;
use diagtool_base::{Diagtool, Outcome, Sack};
use std::process::ExitCode;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "usrsctp_issue788 e223cfa6";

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

    // SPEC: delay   diagtool  sctp.sack until=rtx
    // SPEC: send    testobj   sctp.message sid=0 count=6 each=sctp.dry as delayed
    // SPEC: send    testobj   sctp.message sid=0 as stuck
    // SPEC: sync    stuck_handed_over
    //
    // The testobject sends six messages, each after the previous one has been
    // acknowledged. This is one more than usrsctp tolerates by default
    // (Path.Max.Retrans is 5). Then the application hands over one more
    // message.
    diagtool.set_sack(Sack::AfterRetransmission)?;
    diagtool.sync("stuck_handed_over")?;

    // SPEC: observe diagtool  until=sctp.heartbeat
    // SPEC: check   diagtool  no sctp.data of=stuck
    //
    // Everything before "stuck" has been acknowledged, so usrsctp has no reason
    // to wait. Usually, it sends a message immediately. If the HEARTBEAT comes
    // and "stuck" has not arrived, usrsctp was idle, although it had something
    // to send.
    diagtool.observe_until_heartbeat(|d| d.was_sent("stuck"))?;
    let stuck_not_sent = !diagtool.was_sent("stuck");

    // SPEC: wait    diagtool  sctp.data of=stuck
    //
    // The diagtool answers the HEARTBEAT, and usrsctp considers the path active
    // again. Only now, it sends "stuck".
    diagtool.wait_message("stuck")?;

    // This decides whether the bug was reproduced. This must be true:
    // 1. usrsctp did not send "stuck", although the application had handed it
    //    over and everything before was acknowledged.
    if stuck_not_sent {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
