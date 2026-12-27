// SPDX-License-Identifier: MIT OR Apache-2.0

//! dcsctp discards the missing message when the receive buffer is almost full:
//! https://github.com/webrtc/dcsctp/pull/188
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
const TEST_ID: &str = "dcsctp_pr188 74eb1ed4";

/// Size of the receive buffer in bytes.
const RECEIVE_BUFFER_SIZE: usize = 5 * 1024;

/// The test from the point of view of the application.
fn main() -> Result<(), String> {
    // SPEC: setup   testobj   role=server
    let mut options = Options::default();

    // SPEC: setup   testobj   sctp.rcvbuf=5K
    //
    // 5120 bytes instead of 5 MiB, so that a few messages are enough.
    options.max_receiver_window_buffer_size = RECEIVE_BUFFER_SIZE;

    // Wait until the diagtool has established the association.
    let mut testobject = Testobject::start(TEST_ID, &options)?;

    // Report every message until the association ends.
    testobject.report_messages();

    Ok(())
}
