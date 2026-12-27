/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/*
 * usrsctp stops sending although its peer acknowledges everything:
 * https://github.com/sctplab/usrsctp/issues/788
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
#define TEST_ID "usrsctp_issue788 f69d3ec2"

#define RTO 20                       /* retransmission timeout in milliseconds */
#define HEARTBEAT_INTERVAL (5 * RTO) /* in milliseconds, without sending anything else */
#define DELAYED_MESSAGES 6           /* how many to send */

/* The test from the point of view of the application. */
int main(void)
{
	struct sctp_rtoinfo rto = { .srto_initial = RTO, .srto_min = RTO, .srto_max = RTO };
	struct sctp_paddrparams heartbeat = { .spp_flags = SPP_HB_ENABLE, .spp_hbinterval = HEARTBEAT_INTERVAL };
	struct socket *sock, *assoc;

	/* SPEC: setup   testobj   role=server */
	sock = start();

	/*
	 * SPEC: setup   testobj   sctp.rto=20ms
	 *
	 * A short retransmission timeout (RTO) makes the test shorter.
	 */
	set_option(sock, IPPROTO_SCTP, SCTP_RTOINFO, &rto, sizeof rto);

	/*
	 * SPEC: setup   testobj   sctp.heartbeat=5*sctp.rto
	 *
	 * If usrsctp does not send anything for this long, it checks the path
	 * with a HEARTBEAT. The test uses this to recognize that usrsctp has
	 * stopped sending.
	 */
	set_option(sock, IPPROTO_SCTP, SCTP_PEER_ADDR_PARAMS, &heartbeat, sizeof heartbeat);

	/* Wait until the diagtool has established the association. */
	assoc = accept_association(sock, TEST_ID);

	/*
	 * SPEC: send    testobj   sctp.message sid=0 count=6 each=sctp.dry as delayed
	 * SPEC: send    testobj   sctp.message sid=0 as stuck
	 * SPEC: sync    stuck_handed_over
	 *
	 * The testobject sends six messages, each after the previous one has
	 * been acknowledged. This is one more than usrsctp tolerates by default
	 * (Path.Max.Retrans is 5). Then the application hands over one more
	 * message.
	 */
	for (int i = 0; i < DELAYED_MESSAGES; i++) {
		check(send_message(assoc, 0, "delayed"), "usrsctp_sendv");
		wait_until_acknowledged(assoc);
	}
	check(send_message(assoc, 0, "stuck"), "usrsctp_sendv");
	sync_with_diagtool("stuck_handed_over");

	/* Report every message until the association ends. */
	report_messages(assoc);
	return 0;
}
