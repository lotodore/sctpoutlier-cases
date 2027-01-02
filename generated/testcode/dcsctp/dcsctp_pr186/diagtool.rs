// SPDX-License-Identifier: MIT OR Apache-2.0

//! dcsctp crashes after a message has expired during its retransmission:
//! https://github.com/webrtc/dcsctp/pull/186
//!
//! A large message is sent in several fragments. With message interleaving (RFC
//! 8260), fragments of other messages can be sent between them. An application
//! can also limit the lifetime of a message. When it has expired, no fragment
//! is retransmitted any more.
//!
//! If such a message expires while its fragments wait for their retransmission,
//! dcsctp removes them from its list. But it stops as soon as the packet it is
//! creating is full. A fragment behind this point stays in the list. When the
//! peer then acknowledges everything, dcsctp looks for data that it has already
//! deleted, and crashes (a panic in Rust).
//!
//! The peer does nothing wrong, only its acknowledgements arrive late. Message
//! interleaving is switched off by default in dcsctp.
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
use diagtool_base::{Diagtool, FORWARD_TSN, I_DATA, I_FORWARD_TSN, Outcome, Sack};
use std::process::ExitCode;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "dcsctp_pr186 00208721";

/// Runs the test below and prints its result.
fn main() -> ExitCode {
    println!("sctpoutlier, Copyright (c) 2026 Lothar May, written with Claude Opus 5.6");
    diagtool_base::run(TEST_ID, test)
}

/// The test, step by step.
fn test(diagtool: &mut Diagtool) -> Result<Outcome, String> {
    // SPEC: setup   diagtool  sctp.init ext=forward_tsn,idata streams=4
    // SPEC: connect diagtool
    //
    // Both sides have to support interleaving. Messages can only be abandoned
    // if the peer supports FORWARD-TSN.
    diagtool.connect(4, &[FORWARD_TSN, I_DATA, I_FORWARD_TSN])?;

    // SPEC: stop    diagtool  sctp.sack
    // SPEC: sync    silent
    //
    // From now on, the acknowledgements of the diagtool do not arrive.
    diagtool.set_sack(Sack::Never)?;
    diagtool.sync("silent")?;

    // SPEC: send    testobj   sctp.message sid=1 size=1156 as first
    // SPEC: send    testobj   sctp.message sid=1 size=1156 as second
    // SPEC: send    testobj   sctp.message sid=2 size=6000 max_lifetime=2*sctp.rto as expiring
    // SPEC: send    testobj   sctp.message sid=3 size=1156 as last
    // SPEC: wait    diagtool  sctp.data of=first rtx>=3
    //
    // 1156 bytes are the most that fits into one packet of dcsctp. The third
    // message needs six packets, but dcsctp sends at most four at once.
    // Therefore, the last message gets between its fragments.
    //
    // The first timeout happens before the third message expires, so dcsctp
    // plans to retransmit everything. After a timeout, it may only send one
    // packet until it is acknowledged. This is always the first message. At its
    // third retransmission, the third message has expired.
    let first_tsn = diagtool.wait_sized_message("first", 1156)?;
    diagtool.wait_retransmissions(first_tsn, 3)?;

    // SPEC: send    diagtool  sctp.sack cum_tsn=first.tsn
    // SPEC: wait    diagtool  sctp.data of=last rtx>=1
    //
    // An acknowledgement for the first message arrives. Now dcsctp may send two
    // packets: the second message and the last one. In between, it notices that
    // the third message has expired. The last message fills the packet, so the
    // fragments behind it are forgotten.
    diagtool.send_sack_up_to(first_tsn)?;
    let last_tsn = diagtool.wait_sized_message("last", 1156)?;
    diagtool.wait_retransmissions(last_tsn, 1)?;

    // SPEC: resume  diagtool  sctp.sack
    // SPEC: observe diagtool  until=sctp.heartbeat
    // SPEC: check   testobj   crash
    //
    // The diagtool has received every message long ago. It acknowledges all of
    // them.
    diagtool.set_sack(Sack::Immediately)?;
    diagtool.observe_until_heartbeat(|d| d.has_crashed())?;
    let testobject_crashed = diagtool.has_crashed();

    // This decides whether the bug was reproduced. This must be true:
    // 1. dcsctp has crashed, although the acknowledgement was correct.
    if testobject_crashed {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
