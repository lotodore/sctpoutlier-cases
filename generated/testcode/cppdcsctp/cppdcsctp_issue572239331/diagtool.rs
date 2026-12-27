// SPDX-License-Identifier: MIT OR Apache-2.0

//! cppdcsctp holds back the FORWARD-TSN for an abandoned message:
//! https://issues.webrtc.org/issues/572239331
//!
//! If a message with a limited number of retransmissions is lost, the sender
//! abandons it. It then has to send a FORWARD-TSN, which tells the peer not to
//! wait for this message any longer. Until then, the peer cannot deliver later
//! messages of the same stream. SCTP allows a short delay, but never more than
//! 500 ms (RFC 3758, section 3.5, rules C3 and F3).
//!
//! cppdcsctp did not send another FORWARD-TSN for up to 200 ms after the last
//! one. This is meant for duplicates, but it also affected a FORWARD-TSN for
//! another message. No timer sends it when this time is over. If the
//! application is silent, it is held back until the retransmission timeout
//! (RTO) expires.
//!
//! Fixed in WebRTC by commit e741d2dda61ececf040503855fc7d3b7cd86d15a.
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
use std::time::Duration;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "cppdcsctp_issue572239331 cd87c794";

/// Retransmission timeout (RTO) of the testobject.
const RTO: Duration = Duration::from_secs(2);

/// Runs the test below and prints its result.
fn main() -> ExitCode {
    println!("sctpoutlier, Copyright (c) 2026 Lothar May, written with Claude Opus 5.6");
    diagtool_base::run(TEST_ID, test)
}

/// The test, step by step.
fn test(diagtool: &mut Diagtool) -> Result<Outcome, String> {
    // SPEC: setup   diagtool  sctp.init ext=forward_tsn streams=1
    // SPEC: connect diagtool
    //
    // Messages can only be abandoned if the peer supports FORWARD-TSN.
    diagtool.connect(1, &[FORWARD_TSN])?;

    // SPEC: drop    diagtool  sctp.data of=lost1,lost2
    //
    // The diagtool is going to act as if these two messages had been lost on
    // their way.
    diagtool.drop_first_transmission(&["lost1", "lost2"]);

    // SPEC: send    testobj   sctp.message sid=0 max_rtx=0 as lost1
    // SPEC: send    testobj   sctp.message sid=0 count=3 as later1
    // SPEC: send    testobj   sctp.message sid=0 max_rtx=0 as lost2
    // SPEC: send    testobj   sctp.message sid=0 count=3 as later2
    // SPEC: wait    diagtool  sctp.data of=lost2
    // SPEC: observe diagtool  for=sctp.rto/2
    // SPEC: check   diagtool  no sctp.forward_tsn of=lost2
    //
    // Neither of them may be retransmitted. Three messages arrive after each
    // one, and their acknowledgements report the gap. After the third report,
    // cppdcsctp abandons the lost message. The FORWARD-TSN for the second one
    // is due shortly after the first.
    //
    // A fixed cppdcsctp sends the FORWARD-TSN for the second message
    // immediately. Any other correct implementation has to send it within 500
    // ms.
    let lost2_tsn = diagtool.wait_message("lost2")?;
    diagtool.observe_for(RTO / 2, |d| d.was_skipped(lost2_tsn))?;
    let lost2_not_skipped = !diagtool.was_skipped(lost2_tsn);

    // This decides whether the bug was reproduced. This must be true:
    // 1. The message was abandoned, but the peer was not told in time to skip
    //    it.
    if lost2_not_skipped {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
