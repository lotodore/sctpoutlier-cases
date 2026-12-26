# usrsctp stops sending although its peer acknowledges everything

https://github.com/sctplab/usrsctp/issues/788

usrsctp counts how often its retransmission timer expires. After six times in a
row it considers the path to its peer inactive. An acknowledgement only resets
this counter if it is for a message that was not retransmitted.

In this test, every message is acknowledged, but only after its first
retransmission. After six messages, usrsctp does not send anything new over the
path, although it is the only one, nothing is outstanding and the peer has just
answered. This lasts until usrsctp checks the path with a HEARTBEAT. With the
default settings, this took between 20 and 60 seconds in a few runs.

This is an observation, not a confirmed bug. According to RFC 9260, section 8.2,
an acknowledgement should reset the counter. After a retransmission, the sender
may choose not to do so, but the reason given only applies to a peer with
several addresses: it can be unclear which path has worked. Here, there is only
one. The RFC leaves open what happens if all paths are inactive.

## What the test programs do and do not do

- They only use 127.0.0.1. The SCTP packets are sent over UDP, ports 9899 and 9900.
- They communicate over a TCP connection, port 9898, to coordinate the test execution.
- They do not read or write files and they do not start other programs.
- They need nothing except the Rust standard library, usrsctp and pthread. The Rust
  part contains NO `unsafe` code (verified by the compiler).

## Files

The test consists of two small programs that run against each other. Start
reading with `diagtool.rs`.

| File | Content |
|---|---|
| `diagtool.rs` | the test, step by step: sends hand-made SCTP packets over UDP and decides about the result |
| `testobject.c` | what the application on top of usrsctp does |
| `diagtool_base.rs`, `testobject_base.c`, `testobject_base.h` | common code |

## Build and run

Requires Rust, a C compiler and an installed usrsctp.

```
rustc --edition 2024 -O -o diagtool diagtool.rs
cc -O2 -o testobject testobject.c testobject_base.c -lusrsctp -lpthread

./diagtool      # in the first terminal
./testobject    # in the second terminal
```

With Homebrew on Apple silicon, add `-I/opt/homebrew/include
-L/opt/homebrew/lib` to the `cc` command.

## Result

The diagtool prints all packets and all reports of the testobject. The last line
is the result:

| Last line | Exit code | Meaning |
|---|---|---|
| `RESULT: REPRODUCED` | 0 | the problem described above has occurred |
| `RESULT: NOT REPRODUCED` | 1 | the test is complete, the problem has not occurred |
| `RESULT: ERROR, <reason>` | 2 | the run says nothing about the problem |

## Origin

These programs were written by an AI, Claude by Anthropic,
following a concept that Lothar May worked out together with Claude.

License: MIT OR Apache-2.0
