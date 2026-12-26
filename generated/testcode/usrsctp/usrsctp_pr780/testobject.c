/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/*
 * usrsctp stops retransmitting although data is unacknowledged:
 * https://github.com/sctplab/usrsctp/pull/780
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
#define TEST_ID "usrsctp_pr780 d2578f00"

#define RTO 20                             /* retransmission timeout in milliseconds */
#define HEARTBEAT_INTERVAL (5 * RTO)       /* in milliseconds, without sending anything else */
#define SEND_BUFFER_SIZE (2 * 1024 * 1024) /* in bytes */
#define MEASURE_MESSAGES 10                /* how many to send */
#define MESSAGES_PER_CHECK 1000            /* see send_without_break() */

/*
 * Sends the same message again and again until the diagtool has seen enough. The
 * socket does not block meanwhile, because sending would otherwise wait forever
 * as soon as the send buffer is full. A full buffer is no reason to stop,
 * therefore the result of send_message() does not matter.
 *
 * Looking for the diagtool after every single message would slow this down so
 * much that a race with the timers of usrsctp becomes unlikely.
 */
static void send_without_break(struct socket *assoc, uint16_t sid, const char *text)
{
	check(usrsctp_set_non_blocking(assoc, 1) == 0, "usrsctp_set_non_blocking");
	while (!diagtool_is_waiting())
		for (int i = 0; i < MESSAGES_PER_CHECK; i++)
			send_message(assoc, sid, text);
	check(usrsctp_set_non_blocking(assoc, 0) == 0, "usrsctp_set_non_blocking");
}

/* The test from the point of view of the application. */
int main(void)
{
	struct sctp_rtoinfo rto = { .srto_initial = RTO, .srto_min = RTO, .srto_max = RTO };
	struct sctp_paddrparams heartbeat = { .spp_flags = SPP_HB_ENABLE, .spp_hbinterval = HEARTBEAT_INTERVAL };
	int on = 1;
	int send_buffer = SEND_BUFFER_SIZE;
	struct socket *sock, *assoc;

	/* SPEC: setup   testobj   role=server */
	sock = start();

	/*
	 * SPEC: setup   testobj   sctp.rto=20ms
	 *
	 * A short retransmission timeout (RTO) makes the race more likely and
	 * the test shorter.
	 */
	set_option(sock, IPPROTO_SCTP, SCTP_RTOINFO, &rto, sizeof rto);

	/*
	 * SPEC: setup   testobj   sctp.heartbeat=5*sctp.rto
	 *
	 * If usrsctp does not send anything for this long, it checks the path
	 * with a HEARTBEAT. The test uses this to recognize that usrsctp has
	 * stopped sending. It has to be longer than a correct retransmission
	 * takes, which is about three times the timeout.
	 */
	set_option(sock, IPPROTO_SCTP, SCTP_PEER_ADDR_PARAMS, &heartbeat, sizeof heartbeat);

	/*
	 * SPEC: setup   testobj   sctp.nodelay=on
	 * SPEC: setup   testobj   sctp.sndbuf=2M
	 *
	 * Send every message immediately, and have enough space to keep on
	 * sending while nothing is acknowledged.
	 */
	set_option(sock, IPPROTO_SCTP, SCTP_NODELAY, &on, sizeof on);
	set_option(sock, SOL_SOCKET, SO_SNDBUF, &send_buffer, sizeof send_buffer);

	/* Wait until the diagtool has established the association. */
	assoc = accept_association(sock, TEST_ID);

	/*
	 * SPEC: flood   testobj   sctp.message sid=0 as load until=load_ends
	 * SPEC: sync    load_ends log=off
	 *
	 * The testobject sends without a break and the diagtool acknowledges
	 * nothing. The retransmission timer expires again and again, while the
	 * application is sending. This is where the race happens. Go on after
	 * the third retransmission of the first message.
	 */
	send_without_break(assoc, 0, "load");
	sync_with_diagtool("load_ends");

	/*
	 * SPEC: wait    testobj   sctp.dry
	 * SPEC: sync    all_acknowledged log=off
	 *
	 * Acknowledge everything. The association looks healthy again, but the
	 * counter remains wrong.
	 */
	wait_until_acknowledged(assoc);
	sync_with_diagtool("all_acknowledged");

	/*
	 * SPEC: send    testobj   sctp.message sid=0 count=10 each=sctp.dry as measure
	 * SPEC: sync    rtt_measured
	 *
	 * The testobject sends ten messages, each after the previous one has
	 * been acknowledged. Late acknowledgements (SACK) look like a slow
	 * network, so that usrsctp calculates a timeout above the maximum.
	 */
	for (int i = 0; i < MEASURE_MESSAGES; i++) {
		check(send_message(assoc, 0, "measure"), "usrsctp_sendv");
		wait_until_acknowledged(assoc);
	}
	sync_with_diagtool("rtt_measured");

	/*
	 * SPEC: sync    no_more_sacks
	 * SPEC: send    testobj   sctp.message sid=0 as last
	 *
	 * The testobject sends one last message, which is not acknowledged.
	 * usrsctp has to retransmit it.
	 */
	sync_with_diagtool("no_more_sacks");
	check(send_message(assoc, 0, "last"), "usrsctp_sendv");

	/*
	 * SPEC: sync    observed
	 * SPEC: check   testobj   sctp.status unack>=1
	 *
	 * Ask usrsctp itself whether the last message is still outstanding.
	 */
	sync_with_diagtool("observed");
	report_status(assoc);
	return 0;
}
