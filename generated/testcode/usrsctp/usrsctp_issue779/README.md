# usrsctp loses an unordered message that arrives during a stream reset

https://github.com/sctplab/usrsctp/issues/779

A message can be sent as unordered. It has no sequence number (SSN), and the
receiver has to ignore the field for it. usrsctp does not always do so: while it
has to defer a stream reset because data is missing, it sets newer messages
aside, even those on other streams. When it performs the reset, it treats all of
them as ordered and compares the meaningless number with the expected one.

What happens then depends on the number of ordered messages the stream has
received before. With one, as in this test, the unordered message is lost
without any error, although usrsctp has acknowledged it. The issue describes the
other cases, in which usrsctp aborts the association.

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
