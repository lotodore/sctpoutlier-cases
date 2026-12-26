# cppdcsctp retransmits a message after its lifetime has expired

https://issues.webrtc.org/issues/572113603

An application can limit the lifetime of a message (partial reliability). When
the lifetime has expired, the message is outdated, and SCTP must not transmit or
retransmit it any more (RFC 3758, section 4.1, rule TR4).

cppdcsctp looks for expired messages from the oldest unacknowledged message on,
and stops at the first one that has not expired. If an older message without a
limit has been lost as well, the expired message behind it is not found.
cppdcsctp retransmits both, and the peer receives the outdated message.

Fixed in WebRTC by commit 8bf6fb4d989e656e366613657b2a95b4b917bf15.

## What the test programs do and do not do

- They only use 127.0.0.1. The SCTP packets are sent over UDP, ports 9899 and 9900.
- They communicate over a TCP connection, port 9898, to coordinate the test execution.
- They do not read or write files and they do not start other programs.
- They need nothing except the Rust standard library, the C++ standard library, dcsctp
  and pthread. The Rust part contains NO `unsafe` code (verified by the compiler).

## Files

The test consists of two small programs that run against each other. Start
reading with `diagtool.rs`.

| File | Content |
|---|---|
| `diagtool.rs` | the test, step by step: sends hand-made SCTP packets over UDP and decides about the result |
| `testobject.cc` | what the application on top of dcsctp does |
| `diagtool_base.rs`, `testobject_base.cc`, `testobject_base.h` | common code |

## Build and run

The problem described above occurs with this version, others may already contain a fix:
WebRTC commit c743fa65f59479815d5715564d9caf6fca660cde.

Requires Rust, git and a C++20 compiler.

The testobject needs dcsctp, the C++ SCTP implementation of WebRTC. There is no package
to install it. The script
[build-cppdcsctp.sh](https://github.com/lotodore/sctpoutlier/blob/main/tools/build-cppdcsctp.sh)
downloads and builds it in a directory of your choice, without root and without the build
system of WebRTC. This file is all you need from sctpoutlier. Please read it before you
run it:

```
curl -fO https://raw.githubusercontent.com/lotodore/sctpoutlier/main/tools/build-cppdcsctp.sh
sh build-cppdcsctp.sh ~/cppdcsctp c743fa65f59479815d5715564d9caf6fca660cde
```

Then build and run the test:

```
rustc --edition 2024 -O -o diagtool diagtool.rs
c++ -std=c++20 -O2 -o testobject testobject.cc testobject_base.cc \
    -isystem ~/cppdcsctp/include -L ~/cppdcsctp/lib -lcppdcsctp -lpthread

./diagtool      # in the first terminal
./testobject    # in the second terminal
```

On macOS, add `-framework CoreFoundation` to the `c++` command.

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
