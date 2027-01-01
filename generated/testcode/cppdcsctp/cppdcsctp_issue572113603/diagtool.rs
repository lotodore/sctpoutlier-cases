// SPDX-License-Identifier: MIT OR Apache-2.0

//! cppdcsctp retransmits a message after its lifetime has expired:
//! https://issues.webrtc.org/issues/572113603
//!
//! An application can limit the lifetime of a message (partial reliability).
//! When the lifetime has expired, the message is outdated, and SCTP must not
//! transmit or retransmit it any more (RFC 3758, section 4.1, rule TR4).
//!
//! cppdcsctp looks for expired messages from the oldest unacknowledged message
//! on, and stops at the first one that has not expired. If an older message
//! without a limit has been lost as well, the expired message behind it is not
//! found. cppdcsctp retransmits both, and the peer receives the outdated
//! message.
//!
//! Fixed in WebRTC by commit 8bf6fb4d989e656e366613657b2a95b4b917bf15.
//!
//! This program, the diagtool, sends the SCTP packets and decides whether the
//! bug was reproduced. Start it first, then the testobject.
//!
//! Generated from a test specification. Its lines are quoted with "SPEC:", the
//! text below explains them.

#![forbid(unsafe_code)]

mod diagtool_base;
use diagtool_base::{Diagtool, FORWARD_TSN, Outcome};
use std::process::ExitCode;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "cppdcsctp_issue572113603 60416e01";

/// Runs the test below and prints its result.
fn main() -> ExitCode {
    println!("sctpoutlier, Copyright (c) 2026 Lothar May, written with Claude Opus 5.6");
    diagtool_base::run(TEST_ID, test)
}

/// The test, step by step.
fn test(diagtool: &mut Diagtool) -> Result<Outcome, String> {
    // SPEC: setup   diagtool  sctp.init ext=forward_tsn streams=2
    // SPEC: connect diagtool
    //
    // Messages can only be abandoned if the peer supports FORWARD-TSN.
    diagtool.connect(2, &[FORWARD_TSN])?;

    // SPEC: drop    diagtool  sctp.data of=reliable,limited
    //
    // The diagtool is going to act as if both messages had been lost on their
    // way.
    diagtool.drop_first_transmission(&["reliable", "limited"]);

    // SPEC: send    testobj   sctp.message sid=0 as reliable
    // SPEC: send    testobj   sctp.message sid=1 max_lifetime=sctp.rto/4 as limited
    // SPEC: wait    diagtool  sctp.data of=limited
    //
    // The first message has no limit, so it has to be retransmitted until it
    // arrives. The second one is only valid for a part of the retransmission
    // timeout. It has always expired when the timeout is over.
    let limited_tsn = diagtool.wait_message("limited")?;

    // SPEC: wait    diagtool  sctp.data of=reliable rtx>=1
    //
    // The timeout expires, and the first message is retransmitted. This is
    // correct.
    let reliable_tsn = diagtool.wait_message("reliable")?;
    diagtool.wait_retransmissions(reliable_tsn, 1)?;

    // SPEC: observe diagtool  until=sctp.heartbeat
    // SPEC: check   diagtool  sctp.data rtx of=limited
    //
    // A fixed cppdcsctp has abandoned the second message. It does not send it
    // again, and sends a HEARTBEAT when it is idle.
    diagtool.observe_until_heartbeat(|d| d.retransmissions(limited_tsn) >= 1)?;
    let limited_retransmitted = diagtool.retransmissions(limited_tsn) >= 1;

    // This decides whether the bug was reproduced. This must be true:
    // 1. The message was retransmitted, although its lifetime had expired.
    if limited_retransmitted {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
