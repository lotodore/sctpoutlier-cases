// SPDX-License-Identifier: MIT OR Apache-2.0

//! cppdcsctp retransmits a lost message several times without a reason:
//! https://issues.webrtc.org/issues/572252436
//!
//! If a message is lost, the peer reports the gap in the acknowledgement (SACK)
//! of every message that arrives after it. After the third report, the sender
//! considers the message as lost and retransmits it, without waiting for a
//! timeout (fast retransmit).
//!
//! More of these reports are usually on their way at this moment. The peer has
//! sent them before it could receive the retransmission, so they do not say
//! whether it has arrived. cppdcsctp counted them nevertheless, and
//! retransmitted the message again after every third one. This wastes
//! bandwidth. A message with a limited number of retransmissions could be
//! abandoned, although only one packet was lost.
//!
//! Fixed in WebRTC by commit 55344d2a9f7538abba16cc2640dae54031db37b4.
//!
//! This program, the diagtool, sends the SCTP packets and decides whether the
//! bug was reproduced. Start it first, then the testobject.
//!
//! Generated from a test specification. Its lines are quoted with "SPEC:", the
//! text below explains them.

#![forbid(unsafe_code)]

mod diagtool_base;
use diagtool_base::{Diagtool, Outcome};
use std::process::ExitCode;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "cppdcsctp_issue572252436 18b044c2";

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

    // SPEC: drop    diagtool  sctp.data of=lost
    //
    // The diagtool is going to act as if the first message had been lost on its
    // way.
    diagtool.drop_first_transmission(&["lost"]);

    // SPEC: send    testobj   sctp.message sid=0 as lost
    // SPEC: send    testobj   sctp.message sid=0 count=6 as later
    // SPEC: wait    diagtool  sctp.data of=lost
    //
    // The testobject sends all messages before it looks at the first
    // acknowledgement. The diagtool acknowledges each of the last six messages
    // and reports the gap every time. The first three reports lead to the
    // retransmission. The other three belong to messages that were sent before
    // it.
    let lost_tsn = diagtool.wait_message("lost")?;

    // SPEC: wait    diagtool  sctp.data of=lost rtx>=1
    //
    // The message is retransmitted. This is correct, and this time it arrives.
    diagtool.wait_retransmissions(lost_tsn, 1)?;

    // SPEC: observe diagtool  until=sctp.heartbeat
    // SPEC: check   diagtool  sctp.data rtx>=2 of=lost
    //
    // A fixed cppdcsctp has nothing left to send, and sends a HEARTBEAT when it
    // is idle.
    diagtool.observe_until_heartbeat(|d| d.was_retransmitted(lost_tsn, 2))?;
    let lost_retransmitted_2_times = diagtool.was_retransmitted(lost_tsn, 2);

    // This decides whether the bug was reproduced. This must be true:
    // 1. The message was retransmitted again, although its retransmission was
    //    not lost.
    if lost_retransmitted_2_times {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
