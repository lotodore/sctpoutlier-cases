# dcsctp reports the wrong sequence number for an abandoned message

https://github.com/webrtc/dcsctp/pull/187

An application can limit how often a message is retransmitted (partial
reliability). When dcsctp abandons such a message, it tells its peer not to wait
for it any longer. This chunk (FORWARD-TSN) contains the sequence number (SSN)
of the abandoned message in its stream.

These numbers have 16 bits and start again with 0 after 65535. They are compared
like the hours of a clock: seen from 0, only the numbers up to 32767 are ahead.
dcsctp looks for the greatest number of all abandoned messages and starts with
0, so it never finds one from 32768 on. It reports 0 instead.

As a result, the peer does not know that it has to skip the abandoned message.
It may wait for this message forever and deliver nothing that is sent on the
stream after it.

## What the test programs do and do not do

- They only use 127.0.0.1. The SCTP packets are sent over UDP, ports 9899 and 9900.
- They communicate over a TCP connection, port 9898, to coordinate the test execution.
- They do not read or write files and they do not start other programs.
- The diagtool needs nothing except the Rust standard library. The testobject also
  needs dcsctp and the crates listed in `Cargo.lock`. The files listed below contain
  no `unsafe` code, which the compiler checks.

## Files

The test consists of two small programs that run against each other. Start
reading with `diagtool.rs`.

| File | Content |
|---|---|
| `diagtool.rs` | the test, step by step: sends hand-made SCTP packets over UDP and decides about the result |
| `testobject.rs` | what the application on top of dcsctp does |
| `diagtool_base.rs`, `testobject_base.rs` | common code |
| `Cargo.toml`, `Cargo.lock` | the versions of dcsctp and of the crates it needs, identical in all tests |

## Build and run

Requires Rust. Cargo downloads dcsctp and the crates it needs from crates.io.

```
rustc --edition 2024 -O -o diagtool diagtool.rs
cargo build --release --locked

./diagtool                     # in the first terminal
./target/release/testobject    # in the second terminal
```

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
