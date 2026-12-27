// SPDX-License-Identifier: MIT OR Apache-2.0

//! usrsctp loses an unordered message that arrives during a stream reset:
//! https://github.com/sctplab/usrsctp/issues/779
//!
//! A message can be sent as unordered. It has no sequence number (SSN), and the
//! receiver has to ignore the field for it. usrsctp does not always do so:
//! while it has to defer a stream reset because data is missing, it sets newer
//! messages aside, even those on other streams. When it performs the reset, it
//! treats all of them as ordered and compares the meaningless number with the
//! expected one.
//!
//! What happens then depends on the number of ordered messages the stream has
//! received before. With one, as in this test, the unordered message is lost
//! without any error, although usrsctp has acknowledged it. The issue describes
//! the other cases, in which usrsctp aborts the association.
//!
//! This program, the diagtool, sends the SCTP packets and decides whether the
//! bug was reproduced. Start it first, then the testobject.
//!
//! Generated from a test specification. Its lines are quoted with "SPEC:", the
//! text below explains them.

#![forbid(unsafe_code)]

mod diagtool_base;
use diagtool_base::{Diagtool, Outcome, RE_CONFIG};
use std::process::ExitCode;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "usrsctp_issue779 f81ef672";

// Result codes in the answer to a stream reset, see RFC 6525.
const IN_PROGRESS: u32 = 6;

/// Runs the test below and prints its result.
fn main() -> ExitCode {
    println!("sctpoutlier, Copyright (c) 2026 Lothar May, written with Claude Opus 5.6");
    diagtool_base::run(TEST_ID, test)
}

/// The test, step by step.
fn test(diagtool: &mut Diagtool) -> Result<Outcome, String> {
    // SPEC: setup   diagtool  sctp.init ext=reconfig streams=3
    // SPEC: connect diagtool
    //
    // Stream resets are an extension (RE-CONFIG) that has to be announced.
    diagtool.connect(3, &[RE_CONFIG])?;

    // SPEC: send    diagtool  sctp.data sid=2 as first
    //
    // An ordered message on stream 2, it has SSN 0. From now on, usrsctp
    // expects SSN 1.
    let first = diagtool.data(2, 0, "first");
    diagtool.send(&[&first])?;

    // SPEC: hold    diagtool  sctp.data sid=1 as lost
    // SPEC: send    diagtool  sctp.reconfig out_reset sids=1 last_tsn=lost.tsn as reset1
    // SPEC: wait    diagtool  sctp.reconfig_resp req=reset1.seq result=in_progress
    //
    // The last message on stream 1 gets its transmission number (TSN), but is
    // not sent yet, as if it had been lost. The reset of stream 1 has to wait
    // for it.
    let lost = diagtool.data(1, 0, "lost");
    let reset1 = diagtool.send_stream_reset(&[1], lost.tsn())?;
    if diagtool.wait_stream_reset_result(reset1)? != IN_PROGRESS {
        return Err("reset1 was not answered with IN_PROGRESS".into());
    }

    // SPEC: send    diagtool  sctp.data sid=2 unordered=on as unordered
    //
    // The unordered message. usrsctp sets it aside until the reset of stream 1
    // is done, although stream 2 is not affected by it.
    let unordered = diagtool.unordered_data(2, "unordered");
    diagtool.send(&[&unordered])?;

    // SPEC: release diagtool  lost
    // SPEC: wait    diagtool  sctp.sack cum_tsn>=unordered.tsn
    //
    // The missing message arrives, and usrsctp can perform the reset. It
    // acknowledges everything, so a sender would never send the unordered
    // message again.
    diagtool.send(&[&lost])?;
    diagtool.wait_sack(unordered.tsn())?;

    // SPEC: send    diagtool  sctp.data sid=2 as next
    // SPEC: observe testobj   until=sctp.message of=next
    // SPEC: check   testobj   no sctp.message of=unordered
    //
    // Another ordered message on stream 2. When the application has received
    // it, the unordered message should have been delivered long ago.
    let next = diagtool.data(2, 1, "next");
    diagtool.send(&[&next])?;
    diagtool.observe_until_delivery("next", |d| d.was_delivered("unordered"))?;
    let unordered_not_delivered = !diagtool.was_delivered("unordered");

    // This decides whether the bug was reproduced. This must be true:
    // 1. usrsctp has acknowledged the unordered message, but the application
    //    has only received the one that was sent after it.
    if unordered_not_delivered {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
