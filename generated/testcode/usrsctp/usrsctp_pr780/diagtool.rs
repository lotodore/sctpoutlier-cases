// SPDX-License-Identifier: MIT OR Apache-2.0

//! usrsctp stops retransmitting although data is unacknowledged:
//! https://github.com/sctplab/usrsctp/pull/780
//!
//! usrsctp counts its running retransmission timers. If a timer expires while
//! the application is sending, this counter can become wrong. Later, usrsctp
//! does not start the timer again when it has to, and lost data is never
//! retransmitted.
//!
//! The bug is a race between two threads of usrsctp. It does not occur in every
//! run, and how often it occurs depends on the computer. Repeat the test if
//! necessary.
//!
//! This program, the diagtool, sends the SCTP packets and decides whether the
//! bug was reproduced. Start it first, then the testobject.
//!
//! Generated from a test specification. Its lines are quoted with "SPEC:", the
//! text below explains them.

#![forbid(unsafe_code)]

mod diagtool_base;
use diagtool_base::{Diagtool, Outcome, Sack};
use std::process::ExitCode;
use std::time::Duration;

/// Name of the test and start of the SHA-256 of its specification.
const TEST_ID: &str = "usrsctp_pr780 011d9d4f";

/// Retransmission timeout (RTO) of the testobject.
const RTO: Duration = Duration::from_millis(20);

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

    // SPEC: stop    diagtool  sctp.sack log=off
    // SPEC: flood   testobj   sctp.message sid=0 as load until=load_ends
    // SPEC: wait    diagtool  sctp.data of=load rtx>=3 log=off
    // SPEC: sync    load_ends log=off
    //
    // The testobject sends without a break and the diagtool acknowledges
    // nothing. The retransmission timer expires again and again, while the
    // application is sending. This is where the race happens. Go on after the
    // third retransmission of the first message.
    diagtool.verbose = false;
    diagtool.set_sack(Sack::Never)?;
    let load_tsn = diagtool.wait_message("load")?;
    diagtool.wait_retransmissions(load_tsn, 3)?;
    diagtool.sync("load_ends")?;

    // SPEC: resume  diagtool  sctp.sack log=off
    // SPEC: wait    testobj   sctp.dry
    // SPEC: sync    all_acknowledged log=off
    //
    // Acknowledge everything. The association looks healthy again, but the
    // counter remains wrong.
    diagtool.set_sack(Sack::Immediately)?;
    diagtool.sync("all_acknowledged")?;

    // SPEC: delay   diagtool  sctp.sack by=sctp.rto/2
    // SPEC: send    testobj   sctp.message sid=0 count=10 each=sctp.dry as measure
    // SPEC: sync    rtt_measured
    //
    // The testobject sends ten messages, each after the previous one has been
    // acknowledged. Late acknowledgements (SACK) look like a slow network, so
    // that usrsctp calculates a timeout above the maximum.
    diagtool.verbose = true;
    diagtool.set_sack(Sack::After(RTO / 2))?;
    diagtool.sync("rtt_measured")?;

    // SPEC: stop    diagtool  sctp.sack
    // SPEC: sync    no_more_sacks
    // SPEC: send    testobj   sctp.message sid=0 as last
    // SPEC: wait    diagtool  sctp.data of=last
    //
    // The testobject sends one last message, which is not acknowledged. usrsctp
    // has to retransmit it.
    diagtool.set_sack(Sack::Never)?;
    diagtool.sync("no_more_sacks")?;
    let last_tsn = diagtool.wait_message("last")?;

    // SPEC: observe diagtool  until=sctp.heartbeat
    // SPEC: check   diagtool  no sctp.data rtx of=last
    //
    // A fixed usrsctp retransmits the message. If a HEARTBEAT comes instead,
    // usrsctp was idle and has forgotten about it.
    diagtool.observe_until_heartbeat(|d| d.was_retransmitted(last_tsn, 1))?;
    let last_not_retransmitted = !diagtool.was_retransmitted(last_tsn, 1);

    // SPEC: sync    observed
    // SPEC: check   testobj   sctp.status unack>=1
    //
    // Ask usrsctp itself whether the last message is still outstanding.
    diagtool.sync("observed")?;
    let status = diagtool.wait_report(&["status"])?;
    let data_unacknowledged = !status.contains("unacknowledged=0");

    // This decides whether the bug was reproduced. Both must be true:
    // 1. The last message was not retransmitted, usrsctp was idle instead.
    // 2. usrsctp knows that it is unacknowledged, so it should have been
    //    retransmitted.
    if last_not_retransmitted && data_unacknowledged {
        Ok(Outcome::Reproduced)
    } else {
        Ok(Outcome::NotReproduced)
    }
}
