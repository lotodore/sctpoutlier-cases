# dcsctp discards a message without an answer when the receive buffer is almost full

https://github.com/webrtc/dcsctp/pull/188

If a receiver has no space left and discards a message, it has to send an
acknowledgement (SACK) immediately (RFC 9260, section 6.2). The SACK does not
contain this message, but it tells the sender what has arrived and how much
space is left.

When 90 % of the receive buffer are occupied, dcsctp discards messages without
this SACK. For the sender, this looks as if the network had lost the message or
the SACK.

This is the smaller part of the pull request. The test "dcsctp_pr188" shows the
other one, a stream that is stuck forever. The pull request was not merged yet
when this test was written.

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

The problem described above occurs with this version, others may already contain a fix:
dcsctp 0.1.18.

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

## Authors

Lothar May and Claude Opus 5.6

License: MIT OR Apache-2.0
