// SPDX-License-Identifier: MIT OR Apache-2.0

//! dcsctp crashes after a message has expired during its retransmission:
//! https://github.com/webrtc/dcsctp/pull/186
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
use std::time::Duration;
use testobject_base::{Testobject, filled_up};

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "dcsctp_pr186 00208721";

/// Retransmission timeout (RTO).
const RTO: Duration = Duration::from_millis(200);

/// Length of the message in bytes.
const FIRST_LENGTH: usize = 1156;

/// Length of the message in bytes.
const SECOND_LENGTH: usize = 1156;

/// Length of the message in bytes.
const EXPIRING_LENGTH: usize = 6000;

/// Length of the message in bytes.
const LAST_LENGTH: usize = 1156;

/// The test from the point of view of the application.
fn main() -> Result<(), String> {
    let options = Options {
        // SPEC: setup   testobj   role=server

        // SPEC: setup   testobj   sctp.interleaving=on
        //
        // Without interleaving, all fragments of a message follow each other
        // directly, and dcsctp removes all of them.
        enable_message_interleaving: true,

        // SPEC: setup   testobj   sctp.rto=200ms
        //
        // Unacknowledged data is retransmitted when the retransmission timeout
        // (RTO) expires.
        rto_initial: RTO,
        rto_min: RTO,
        rto_max: RTO,

        // SPEC: setup   testobj   sctp.heartbeat=5*sctp.rto
        //
        // If dcsctp does not send anything for this long, it checks the path
        // with a HEARTBEAT. This shows that it is still alive and has nothing
        // else to do.
        heartbeat_interval: 5 * RTO,
        ..Options::default()
    };

    // Wait until the diagtool has established the association.
    let mut testobject = Testobject::start(TEST_ID, &options)?;

    // SPEC: sync    silent
    //
    // From now on, the acknowledgements of the diagtool do not arrive.
    testobject.sync_with_diagtool("silent")?;

    // SPEC: send    testobj   sctp.message sid=1 size=1156 as first
    // SPEC: send    testobj   sctp.message sid=1 size=1156 as second
    // SPEC: send    testobj   sctp.message sid=2 size=6000 max_lifetime=2*sctp.rto as expiring
    // SPEC: send    testobj   sctp.message sid=3 size=1156 as last
    //
    // 1156 bytes are the most that fits into one packet of dcsctp. The third
    // message needs six packets, but dcsctp sends at most four at once.
    // Therefore, the last message gets between its fragments.
    let first_text = filled_up("first", FIRST_LENGTH);
    testobject.send_message(1, first_text)?;
    let second_text = filled_up("second", SECOND_LENGTH);
    testobject.send_message(1, second_text)?;
    let expiring_text = filled_up("expiring", EXPIRING_LENGTH);
    testobject.send_expiring_message(2, expiring_text, 2 * RTO)?;
    let last_text = filled_up("last", LAST_LENGTH);
    testobject.send_message(3, last_text)?;

    // Report every message until the association ends.
    testobject.report_messages();

    Ok(())
}
