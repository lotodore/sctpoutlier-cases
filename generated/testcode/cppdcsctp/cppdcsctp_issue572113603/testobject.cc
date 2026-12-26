// SPDX-License-Identifier: MIT OR Apache-2.0
//
// cppdcsctp retransmits a message after its lifetime has expired:
// https://issues.webrtc.org/issues/572113603
//
// This program, the testobject, is a small application on top of dcsctp, the
// C++ SCTP implementation of WebRTC. It reports to the diagtool what the
// application sees. Start the diagtool first, then this program. The test is
// explained in diagtool.rs.
//
// Generated from a test specification. Its lines are quoted with "SPEC:", the
// text below explains them.
#include <exception>
#include <iostream>

#include "testobject_base.h"

// Name of the test and start of the SHA-256 of its specification.
constexpr char TEST_ID[] = "cppdcsctp_issue572113603 074c0133";

// Retransmission timeout (RTO) in milliseconds.
constexpr int RTO = 200;

// In milliseconds, without sending anything else.
constexpr int HEARTBEAT_INTERVAL = 5 * RTO;

// In milliseconds, then the message is abandoned.
constexpr int LIMITED_LIFETIME = RTO / 4;

// The test from the point of view of the application.
static void test() {
  // SPEC: setup   testobj   role=server
  dcsctp::DcSctpOptions options;

  // SPEC: setup   testobj   sctp.rto=200ms
  //
  // Lost messages are retransmitted when the retransmission timeout (RTO)
  // expires.
  options.rto_initial = dcsctp::DurationMs(RTO);
  options.rto_min = dcsctp::DurationMs(RTO);
  options.rto_max = dcsctp::DurationMs(RTO);

  // SPEC: setup   testobj   sctp.heartbeat=5*sctp.rto
  //
  // If cppdcsctp does not send anything for this long, it checks the path with
  // a HEARTBEAT. The test uses this to recognize that nothing else is going to
  // be retransmitted. It has to be longer than a correct retransmission takes.
  options.heartbeat_interval = dcsctp::DurationMs(HEARTBEAT_INTERVAL);

  // SPEC: setup   testobj   sctp.nodelay=on
  //
  // Send the second message immediately, although the first one is not
  // acknowledged. cppdcsctp always does this. Other implementations could wait
  // until the second message has expired, and never send it.
  // Nothing to do, dcsctp has no such option.

  // Wait until the diagtool has established the association.
  Testobject testobject(TEST_ID, options);

  // SPEC: send    testobj   sctp.message sid=0 as reliable
  // SPEC: send    testobj   sctp.message sid=1 max_lifetime=sctp.rto/4 as limited
  //
  // The first message has no limit, so it has to be retransmitted until it
  // arrives. The second one is only valid for a part of the retransmission
  // timeout. It has always expired when the timeout is over.
  check(testobject.send_message(0, "reliable"), "cannot send");
  check(testobject.send_expiring_message(1, "limited", LIMITED_LIFETIME), "cannot send");

  // Report every message until the association ends.
  testobject.report_messages();
}

// Runs the test above and prints the error if it fails.
int main() {
  try {
    test();
    return 0;
  } catch (const std::exception& error) {
    std::cerr << "error: " << error.what() << "\n";
    return 1;
  }
}
