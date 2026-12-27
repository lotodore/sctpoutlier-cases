# sctpoutlier-cases

Reproduces known problems of SCTP implementations, packet by packet. Every test consists
of two small programs that run against each other:

- the **diagtool** (Rust) sends hand-made SCTP packets over UDP and can deviate from
  the protocol wherever the test needs it,
- the **testobject** is an ordinary application on top of the implementation under test:
  [usrsctp](https://github.com/sctplab/usrsctp) (C),
  [dcsctp](https://github.com/webrtc/dcsctp) (Rust) or cppdcsctp, which is our name for
  the [C++ version of dcsctp](https://webrtc.googlesource.com/src/+/refs/heads/main/net/dcsctp/)
  in WebRTC.

Every test was made for one of these implementations, and its name says which one. The
others run the same test as a cross-check, nothing is expected to be reproduced there.

## What the test programs do and do not do

- They only use 127.0.0.1. The SCTP packets are sent over UDP, ports 9899 and 9900.
  If a test uses other local addresses, its README says so.
- They communicate over a TCP connection, port 9898, to coordinate the test execution.
- They do not read or write files and they do not start other programs.
- They need nothing except the Rust standard library and the implementation under test,
  for usrsctp also pthread, for dcsctp also the crates it depends on, for cppdcsctp also
  pthread and the C++ standard library. The Rust code in
  this repository contains NO `unsafe`.

## Files

The code of a test is meant to be read before it is run. It is in
`generated/testcode/<implementation>/<test>/`. For usrsctp, it consists of six files:

| File | Content |
|---|---|
| `README.md` | what the test shows, how to build and run it |
| `diagtool.rs` | the test, step by step, and the decision whether the bug was reproduced |
| `testobject.c` | what the application on top of usrsctp does |
| `diagtool_base.rs`, `testobject_base.c`, `testobject_base.h` | common code |

Start with `diagtool.rs`. For dcsctp, the testobject consists of `testobject.rs`,
`testobject_base.rs`, `Cargo.toml` and `Cargo.lock`. For cppdcsctp, the files are the same
as for usrsctp, but in C++ (`.cc`).

## Run a test

Requires Rust, a C compiler and an installed usrsctp.

```
cd generated/testcode/usrsctp/usrsctp_issue760
rustc --edition 2024 -O -o diagtool diagtool.rs
cc -O2 -o testobject testobject.c testobject_base.c -lusrsctp -lpthread

./diagtool      # in the first terminal
./testobject    # in the second terminal
```

With Homebrew on Apple silicon, add `-I/opt/homebrew/include
-L/opt/homebrew/lib` to the `cc` command. The README of every test for dcsctp
contains the commands for dcsctp.

The diagtool prints all packets and all reports of the testobject. The last line
is the result:

| Last line | Exit code | Meaning |
|---|---|---|
| `RESULT: REPRODUCED` | 0 | the problem has occurred |
| `RESULT: NOT REPRODUCED` | 1 | the test is complete, the problem has not occurred |
| `RESULT: ERROR, <reason>` | 2 | the run says nothing about the problem |

The testobject ends together with the association. If the diagtool fails before
there is one, end the testobject with Ctrl+C.

## Tests

| Test | Purpose |
|---|---|
| `usrsctp_issue760` | [usrsctp issue #760](https://github.com/sctplab/usrsctp/issues/760): messages from before a stream reset are delivered after it |
| `usrsctp_pr780` | [usrsctp pull request #780](https://github.com/sctplab/usrsctp/pull/780): the sender falls silent although data is unacknowledged |
| `usrsctp_issue779` | [usrsctp issue #779](https://github.com/sctplab/usrsctp/issues/779): an unordered message that arrives during a stream reset is acknowledged, but lost |
| `usrsctp_issue788` | [usrsctp issue #788](https://github.com/sctplab/usrsctp/issues/788): the sender pauses until the next HEARTBEAT although everything is acknowledged. An observation, not a confirmed bug |
| `dcsctp_pr187` | [dcsctp pull request #187](https://github.com/webrtc/dcsctp/pull/187): dcsctp reports the wrong sequence number for an abandoned message |
| `dcsctp_pr188` | [dcsctp pull request #188](https://github.com/webrtc/dcsctp/pull/188): dcsctp discards the missing message when the receive buffer is almost full. Not fixed yet |
| `dcsctp_pr188_sack` | [dcsctp pull request #188](https://github.com/webrtc/dcsctp/pull/188), the second part: dcsctp discards a message without an answer when the receive buffer is almost full. Not fixed yet |
| `cppdcsctp_issue572113603` | [WebRTC issue 572113603](https://issues.webrtc.org/issues/572113603): cppdcsctp retransmits a message after its lifetime has expired. Fixed in WebRTC since 2026-10-12 |
| `cppdcsctp_issue572252436` | [WebRTC issue 572252436](https://issues.webrtc.org/issues/572252436): cppdcsctp retransmits a lost message several times without a reason. Fixed in WebRTC since 2026-10-14 |
| `cppdcsctp_issue572239331` | [WebRTC issue 572239331](https://issues.webrtc.org/issues/572239331): cppdcsctp tells the peer too late to skip an abandoned message. Fixed in WebRTC since 2026-10-16 |

`usrsctp_pr780` is a race. It is not reproduced in every run, and the rate depends
on the computer.

## Repeat a test

The code is generated by [sctpoutlier](https://github.com/lotodore/sctpoutlier) from the
specifications in `testspecs/`. This program is not needed to reproduce a bug. It builds
both programs with the commands from above and runs them repeatedly:

```
cargo install --git https://github.com/lotodore/sctpoutlier sctpoutlier
cargo outlier build usrsctp_issue760
cargo outlier run usrsctp_issue760 --repeat 100
```

```
RESULT test=usrsctp_issue760 testobj=usrsctp runs=100 reproduced=100 not_reproduced=0 error=0 first=1
```

Every run starts new processes. The first error ends the series, because it would
most likely occur in every further run. The logs of the first reproduced run, the
first run without the bug and the error are kept in `generated/testlog/`.

The exit code is 0 if the bug has occurred at least once. With `--expect fixed`
it is 0 if the bug has never occurred. It is 1 if the expectation was not met and
2 after an error.

Without `--testobj`, both commands use the implementation the test was made for.
`--testobj` selects another one, for example dcsctp:

```
cargo outlier build usrsctp_issue760 --testobj dcsctp
cargo outlier run usrsctp_issue760 --testobj dcsctp --repeat 100 --expect fixed
```

### Another version of the implementation

The README of a test names a version with the bug if its specification contains one
(`affected`). `build` then prints whether it has found the same version.

`build` accepts the location of another version:

- `--usrsctp <prefix>`: where usrsctp is installed, the directory that contains
  `include/usrsctp.h`.
- `--dcsctp <directory>`: a checkout of dcsctp. Without it, Cargo uses the version in
  `Cargo.lock`. This version, 0.1.18, still contains the bugs of `dcsctp_pr187`,
  `dcsctp_pr188` and `dcsctp_pr188_sack`.

```
git clone https://github.com/webrtc/dcsctp ../dcsctp
cargo outlier build dcsctp_pr187 --dcsctp ../dcsctp
cargo outlier run dcsctp_pr187 --repeat 100 --expect fixed
```

### cppdcsctp

There is no package of the C++ version of dcsctp, so it has to be built first. The script
[build-cppdcsctp.sh](https://github.com/lotodore/sctpoutlier/blob/main/tools/build-cppdcsctp.sh)
does this on Linux and macOS. It needs git and a C++20 compiler, but nothing else from
sctpoutlier. Please read it before you run it:

```
curl -fO https://raw.githubusercontent.com/lotodore/sctpoutlier/main/tools/build-cppdcsctp.sh
sh build-cppdcsctp.sh ~/cppdcsctp
```

`build` needs the directory, `run` does not:

```
cargo outlier build usrsctp_issue760 --testobj cppdcsctp --cppdcsctp ~/cppdcsctp
cargo outlier run usrsctp_issue760 --testobj cppdcsctp --repeat 100 --expect fixed
```

A commit ID of WebRTC as the second argument of the script selects another version, in a
directory of its own.

## Test specifications

Comments in the code that start with `SPEC:` quote the specification, and the first
eight digits of its hash are part of the code. `cargo outlier check --all` checks that the
code in this repository is exactly what belongs to the specifications.
[LANGUAGE.md](https://github.com/lotodore/sctpoutlier/blob/main/LANGUAGE.md) describes their
language.

## Contribute a test

New tests are welcome as a pull request. It should contain the specification, the code
generated from it and a line in the table above. `cargo outlier check --all` has to pass.
Please describe which versions you have tested, how often, and with which result.

[CLAUDE.md](CLAUDE.md) describes step by step how to write a test. It is made for
[Claude Code](https://claude.com/claude-code), which reads it automatically when it is
started in this directory, but it can also be read as a guide.

If a test crashes the implementation or corrupts its memory, and the problem is not public
or not fixed yet, please report it to the maintainers of the implementation privately first.

If something is missing in the language, please open an
[issue for sctpoutlier](https://github.com/lotodore/sctpoutlier/issues).

## Authors

Lothar May and Claude Opus 5.6

## License

MIT OR Apache-2.0
