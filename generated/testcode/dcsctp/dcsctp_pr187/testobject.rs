// SPDX-License-Identifier: MIT OR Apache-2.0

//! dcsctp reports the wrong sequence number for an abandoned message:
//! https://github.com/webrtc/dcsctp/pull/187
//!
//! This program, the testobject, is a small application on top of dcsctp. It
//! reports to the diagtool what the application sees. Start the diagtool first,
//! then this program. The test is explained in diagtool.rs.
//!
//! Generated from a test specification. Its lines are quoted with "SPEC:", the
//! text below explains them.

#![forbid(unsafe_code)]

mod testobject_base;
use dcsctp::api::Options;
use testobject_base::Testobject;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "dcsctp_pr187 723a39f0";

/// How many messages to send.
const EARLIER_MESSAGES: u32 = 32768;

/// How many messages to send.
const LATER_MESSAGES: u32 = 3;

/// The test from the point of view of the application.
fn main() -> Result<(), String> {
    // SPEC: setup   testobj   role=server
    let options = Options::default();

    // Wait until the diagtool has established the association.
    let mut testobject = Testobject::start(TEST_ID, &options)?;

    // SPEC: send    testobj   sctp.message sid=0 count=32768 as earlier
    // SPEC: wait    testobj   sctp.dry
    // SPEC: sync    half_of_all_numbers log=off
    //
    // The first 32768 messages use the sequence numbers from 0 to 32767. All of
    // them arrive. The packets are not logged, because there are so many of
    // them.
    for _ in 0..EARLIER_MESSAGES {
        testobject.send_message(0, "earlier")?;
    }
    testobject.wait_until_acknowledged()?;
    testobject.sync_with_diagtool("half_of_all_numbers")?;

    // SPEC: sync    ready
    //
    // From now on, every packet is logged.
    testobject.sync_with_diagtool("ready")?;

    // SPEC: send    testobj   sctp.message sid=0 max_rtx=0 as abandoned
    //
    // The next message has the sequence number 32768. It must not be
    // retransmitted, so it is abandoned.
    testobject.send_unreliable_message(0, "abandoned", 0)?;

    // SPEC: send    testobj   sctp.message sid=0 count=3 as later
    //
    // Each of these messages leads to an acknowledgement (SACK) that reports
    // the gap. After the third one, dcsctp considers the message before them as
    // lost, without waiting for a timeout.
    for _ in 0..LATER_MESSAGES {
        testobject.send_message(0, "later")?;
    }

    // Report every message until the association ends.
    testobject.report_messages();

    Ok(())
}
