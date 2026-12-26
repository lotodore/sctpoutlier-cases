# usrsctp delivers messages from before a stream reset after it

https://github.com/sctplab/usrsctp/issues/760

A stream reset makes the sequence numbers (SSN) of a stream start again with 0.
usrsctp has to defer a reset as long as data is missing. When the data arrives
later, it does not catch up on the reset immediately. Messages on a different
stream remain set aside until then, even beyond a reset of their own stream.

As a result, the application receives old messages after the reset of their
stream. The first new message no longer matches the expected sequence number,
and usrsctp aborts the association.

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
