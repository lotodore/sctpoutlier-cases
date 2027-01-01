// SPDX-License-Identifier: MIT OR Apache-2.0

//! usrsctp delivers messages from before a stream reset after it:
//! https://github.com/sctplab/usrsctp/issues/760
//!
//! A stream reset makes the sequence numbers (SSN) of a stream start again with
//! 0. usrsctp has to defer a reset as long as data is missing. When the data
//! arrives later, it does not catch up on the reset immediately. Messages on a
//! different stream remain set aside until then, even beyond a reset of their
//! own stream.
//!
//! As a result, the application receives old messages after the reset of their
//! stream. The first new message no longer matches the expected sequence
//! number, and usrsctp aborts the association.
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
const TEST_ID: &str = "usrsctp_issue760 13a80c9f";

// Result codes in the answer to a stream reset, see RFC 6525.
const PERFORMED: u32 = 1;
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

    // SPEC: hold    diagtool  sctp.data sid=1 as lost
    // SPEC: send    diagtool  sctp.data sid=1 as last
    //
    // Create a gap: "lost" gets the first sequence number (TSN), but is not
    // sent yet. usrsctp only receives "last" and has to wait for "lost".
    let lost = diagtool.data(1, 0, "lost");
    let last = diagtool.data(1, 1, "last");
    diagtool.send(&[&last])?;

    // SPEC: send    diagtool  sctp.reconfig out_reset sids=1 last_tsn=last.tsn as reset1
    // SPEC: wait    diagtool  sctp.reconfig_resp req=reset1.seq result=in_progress
    //
    // Reset stream 1. usrsctp has to defer this, because "lost" is missing.
    let reset1 = diagtool.send_stream_reset(&[1], last.tsn())?;
    if diagtool.wait_stream_reset_result(reset1)? != IN_PROGRESS {
        return Err("reset1 was not answered with IN_PROGRESS".into());
    }

    // SPEC: send    diagtool  sctp.data sid=2 as old
    // SPEC: send    diagtool  sctp.data sid=2 as old2
    //
    // Two messages on stream 2. usrsctp sets them aside until the reset of
    // stream 1 is done, although stream 2 is not affected by it. There are two
    // of them, so that the sequence number of "fresh" is wrong later: usrsctp
    // expects 2 and gets 0.
    let old = diagtool.data(2, 0, "old");
    diagtool.send(&[&old])?;
    let old2 = diagtool.data(2, 1, "old2");
    diagtool.send(&[&old2])?;

    // SPEC: release diagtool  lost
    // SPEC: wait    diagtool  sctp.sack cum_tsn>=old2.tsn
    //
    // Close the gap. usrsctp acknowledges everything and could perform the
    // reset of stream 1 now, but it does not. "old" and "old2" remain set
    // aside.
    diagtool.send(&[&lost])?;
    diagtool.wait_sack(old2.tsn())?;

    // SPEC: send    diagtool  sctp.reconfig out_reset sids=2 last_tsn=old2.tsn as reset2
    // SPEC: wait    diagtool  sctp.reconfig_resp req=reset2.seq
    //
    // Reset stream 2. The answer is evaluated at the end: a usrsctp with the
    // bug reports that the reset was performed, although "old" and "old2" have
    // not been delivered yet. A fixed one may report something else here.
    let reset2 = diagtool.send_stream_reset(&[2], old2.tsn())?;
    let reset2_result = diagtool.wait_stream_reset_result(reset2)?;

    // SPEC: send    diagtool  sctp.data sid=2 ssn=0 as fresh
    //
    // First message on stream 2 after the reset, it starts again with SSN 0. It
    // makes usrsctp catch up on the reset of stream 1 and deliver what was set
    // aside.
    let fresh = diagtool.data(2, 0, "fresh");
    diagtool.send(&[&fresh])?;

    // SPEC: observe testobj   until=sctp.ended
    // SPEC: check   diagtool  sctp.reconfig_resp req=reset2.seq result=performed
    // SPEC: check   testobj   no sctp.message of=fresh
    //
    // Either "fresh" is delivered to the application, or the association ends
    // before.
    diagtool.observe_until_end(|d| d.was_delivered("fresh"))?;
    let reset2_performed = reset2_result == PERFORMED;
    let fresh_not_delivered = !diagtool.was_delivered("fresh");

    // This decides whether the bug was reproduced. Both must be true:
    // 1. usrsctp has reported that the reset of stream 2 was performed.
    // 2. The first message after this reset was not delivered, the association
    //    has ended instead.
    if reset2_performed && fresh_not_delivered {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
