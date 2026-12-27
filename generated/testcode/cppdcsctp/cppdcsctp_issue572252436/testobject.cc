// SPDX-License-Identifier: MIT OR Apache-2.0
//
// cppdcsctp retransmits a lost message several times without a reason:
// https://issues.webrtc.org/issues/572252436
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
constexpr char TEST_ID[] = "cppdcsctp_issue572252436 18cf1417";

// Retransmission timeout (RTO) in milliseconds.
constexpr int RTO = 500;

// In milliseconds, without sending anything else.
constexpr int HEARTBEAT_INTERVAL = 2 * RTO;

// How many messages to send.
constexpr int LATER_MESSAGES = 6;

// The test from the point of view of the application.
static void test() {
  // SPEC: setup   testobj   role=server
  dcsctp::DcSctpOptions options;

  // SPEC: setup   testobj   sctp.rto=500ms
  //
  // The retransmission timeout (RTO) is not needed in this test. It is long, so
  // that it does not expire and cause a retransmission of its own.
  options.rto_initial = dcsctp::DurationMs(RTO);
  options.rto_min = dcsctp::DurationMs(RTO);
  options.rto_max = dcsctp::DurationMs(RTO);

  // SPEC: setup   testobj   sctp.heartbeat=2*sctp.rto
  //
  // If cppdcsctp does not send anything for this long, it checks the path with
  // a HEARTBEAT. The test uses this to recognize that nothing else is going to
  // be retransmitted.
  options.heartbeat_interval = dcsctp::DurationMs(HEARTBEAT_INTERVAL);

  // SPEC: setup   testobj   sctp.nodelay=on
  //
  // Send every message immediately in a packet of its own. cppdcsctp always
  // does this.
  // Nothing to do, dcsctp has no such option.

  // Wait until the diagtool has established the association.
  Testobject testobject(TEST_ID, options);

  // SPEC: send    testobj   sctp.message sid=0 as lost
  // SPEC: send    testobj   sctp.message sid=0 count=6 as later
  //
  // The testobject sends all messages before it looks at the first
  // acknowledgement. The diagtool acknowledges each of the last six messages
  // and reports the gap every time. The first three reports lead to the
  // retransmission. The other three belong to messages that were sent before
  // it.
  check(testobject.send_message(0, "lost"), "cannot send");
  for (int i = 0; i < LATER_MESSAGES; i++) {
    check(testobject.send_message(0, "later"), "cannot send");
  }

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
