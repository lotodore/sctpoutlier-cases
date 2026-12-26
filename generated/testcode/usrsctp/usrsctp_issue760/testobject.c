/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/*
 * usrsctp delivers messages from before a stream reset after it:
 * https://github.com/sctplab/usrsctp/issues/760
 *
 * This program, the testobject, is a small application on top of usrsctp. It
 * reports to the diagtool what the application sees. Start the diagtool first,
 * then this program. The test is explained in diagtool.rs.
 *
 * Generated from a test specification. Its lines are quoted with "SPEC:", the
 * text below explains them.
 */
#include "testobject_base.h"

/* Name of the test and start of the SHA-256 of its specification. */
#define TEST_ID "usrsctp_issue760 e6e67907"

/* The test from the point of view of the application. */
int main(void)
{
	struct sctp_assoc_value allow_reset = { .assoc_value = SCTP_ENABLE_RESET_STREAM_REQ };
	struct socket *sock, *assoc;

	/* SPEC: setup   testobj   role=server */
	sock = start();

	/*
	 * SPEC: setup   testobj   sctp.enable_stream_reset=on
	 *
	 * Without this option, usrsctp rejects the stream resets of the
	 * diagtool.
	 */
	set_option(sock, IPPROTO_SCTP, SCTP_ENABLE_STREAM_RESET, &allow_reset, sizeof allow_reset);

	/* Wait until the diagtool has established the association. */
	assoc = accept_association(sock, TEST_ID);

	/*
	 * SPEC: wait    testobj   sctp.message of=fresh or sctp.ended
	 *
	 * Either "fresh" is delivered to the application, or the association
	 * ends before.
	 *
	 * Report every message until the association ends.
	 */
	report_messages(assoc);
	return 0;
}
