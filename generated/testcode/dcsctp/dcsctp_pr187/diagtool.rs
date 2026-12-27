// SPDX-License-Identifier: MIT OR Apache-2.0

//! dcsctp reports the wrong sequence number for an abandoned message:
//! https://github.com/webrtc/dcsctp/pull/187
//!
//! An application can limit how often a message is retransmitted (partial
//! reliability). When dcsctp abandons such a message, it tells its peer not to
//! wait for it any longer. This chunk (FORWARD-TSN) contains the sequence
//! number (SSN) of the abandoned message in its stream.
//!
//! These numbers have 16 bits and start again with 0 after 65535. They are
//! compared like the hours of a clock: seen from 0, only the numbers up to
//! 32767 are ahead. dcsctp looks for the greatest number of all abandoned
//! messages and starts with 0, so it never finds one from 32768 on. It reports
//! 0 instead.
//!
//! As a result, the peer does not know that it has to skip the abandoned
//! message. It may wait for this message forever and deliver nothing that is
//! sent on the stream after it.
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
const TEST_ID: &str = "dcsctp_pr187 162110fd";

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

    // SPEC: drop    diagtool  sctp.data of=abandoned
    //
    // Later, the diagtool is going to act as if the message "abandoned" had
    // been lost on its way. It acknowledges everything else.
    diagtool.drop_first_transmission(&["abandoned"]);

    // SPEC: send    testobj   sctp.message sid=0 count=32768 as earlier
    // SPEC: wait    testobj   sctp.dry
    // SPEC: sync    half_of_all_numbers log=off
    //
    // The first 32768 messages use the sequence numbers from 0 to 32767. All of
    // them arrive. The packets are not logged, because there are so many of
    // them.
    diagtool.verbose = false;
    diagtool.sync("half_of_all_numbers")?;

    // SPEC: sync    ready
    //
    // From now on, every packet is logged.
    diagtool.verbose = true;
    diagtool.sync("ready")?;

    // SPEC: send    testobj   sctp.message sid=0 max_rtx=0 as abandoned
    // SPEC: send    testobj   sctp.message sid=0 count=3 as later
    // SPEC: wait    diagtool  sctp.forward_tsn of=abandoned
    // SPEC: check   diagtool  sctp.forward_tsn of=abandoned ssn!=abandoned.ssn
    //
    // The next message has the sequence number 32768. It must not be
    // retransmitted, so it is abandoned.
    //
    // Each of these messages leads to an acknowledgement (SACK) that reports
    // the gap. After the third one, dcsctp considers the message before them as
    // lost, without waiting for a timeout.
    //
    // dcsctp skips the abandoned message with and without the bug. A fixed
    // dcsctp also reports its sequence number.
    let abandoned_tsn = diagtool.wait_message("abandoned")?;
    diagtool.wait_forward_tsn(abandoned_tsn)?;
    let abandoned_ssn_not_reported = !diagtool.was_skipped_with_its_ssn(abandoned_tsn);

    // This decides whether the bug was reproduced. This must be true:
    // 1. dcsctp has skipped the abandoned message, but has not reported its
    //    sequence number.
    if abandoned_ssn_not_reported {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
