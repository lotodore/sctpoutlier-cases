/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/*
 * An SCTP server based on usrsctp. It only talks to this computer and reports to
 * the diagtool what the application sees.
 *
 * The tests share this code, but every one only contains the parts it needs. The
 * functions are explained in testobject_base.c.
 */
#ifndef TESTOBJECT_BASE_H
#define TESTOBJECT_BASE_H

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/socket.h>
#include <usrsctp.h>

/* Connection to the diagtool. Everything written to it appears in its log. */
extern FILE *to_diagtool;

void check(bool ok, const char *what);

/* Start and association */
struct socket *start(void);
void set_option(struct socket *sock, int level, int option, const void *value, socklen_t size);
struct socket *accept_association(struct socket *sock, const char *id);

/* What the application does */
bool send_message(struct socket *assoc, uint16_t sid, const char *text);
void wait_until_acknowledged(struct socket *assoc);
void report_status(struct socket *assoc);

/* Staying in step with the diagtool */
bool diagtool_is_waiting(void);
void sync_with_diagtool(const char *name);

#endif
