// SPDX-License-Identifier: MIT OR Apache-2.0
//
// cppdcsctp holds back the FORWARD-TSN for an abandoned message:
// https://issues.webrtc.org/issues/572239331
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
constexpr char TEST_ID[] = "cppdcsctp_issue572239331 cd87c794";

// Retransmission timeout (RTO) in milliseconds.
constexpr int RTO = 2000;

// How many messages to send.
constexpr int LATER1_MESSAGES = 3;

// How many messages to send.
constexpr int LATER2_MESSAGES = 3;

// The test from the point of view of the application.
static void test() {
  // SPEC: setup   testobj   role=server
  dcsctp::DcSctpOptions options;

  // SPEC: setup   testobj   sctp.rto=2s
  //
  // With the bug, the FORWARD-TSN is held back until the RTO expires. The test
  // only waits for half of this time. This is still much longer than the 500 ms
  // that are allowed.
  options.rto_initial = dcsctp::DurationMs(RTO);
  options.rto_min = dcsctp::DurationMs(RTO);
  options.rto_max = dcsctp::DurationMs(RTO);

  // SPEC: setup   testobj   sctp.nodelay=on
  //
  // Send every message immediately in a packet of its own. cppdcsctp always
  // does this.
  // Nothing to do, dcsctp has no such option.

  // Wait until the diagtool has established the association.
  Testobject testobject(TEST_ID, options);

  // SPEC: send    testobj   sctp.message sid=0 max_rtx=0 as lost1
  // SPEC: send    testobj   sctp.message sid=0 count=3 as later1
  // SPEC: send    testobj   sctp.message sid=0 max_rtx=0 as lost2
  // SPEC: send    testobj   sctp.message sid=0 count=3 as later2
  //
  // Neither of them may be retransmitted. Three messages arrive after each one,
  // and their acknowledgements report the gap. After the third report,
  // cppdcsctp abandons the lost message. The FORWARD-TSN for the second one is
  // due shortly after the first.
  check(testobject.send_unreliable_message(0, "lost1", 0), "cannot send");
  for (int i = 0; i < LATER1_MESSAGES; i++) {
    check(testobject.send_message(0, "later1"), "cannot send");
  }
  check(testobject.send_unreliable_message(0, "lost2", 0), "cannot send");
  for (int i = 0; i < LATER2_MESSAGES; i++) {
    check(testobject.send_message(0, "later2"), "cannot send");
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
