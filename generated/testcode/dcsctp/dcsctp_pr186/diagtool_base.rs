// SPDX-License-Identifier: MIT OR Apache-2.0

//! A minimal SCTP endpoint over UDP that sends exactly what the test asks for. It
//! only talks to this computer and uses nothing but the Rust standard library.
//!
//! The tests share this code, but every one only contains the parts it needs.
//!
//! Automatic behavior is limited to the handshake, SACKs, HEARTBEAT-ACKs and an
//! ABORT at the end. There are no retransmissions, because nothing gets lost on
//! the loopback interface.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

// Addresses. All of them are local, nothing leaves this computer.
const CONTROL_ADDR: &str = "127.0.0.1:9898"; // TCP, reports of the testobject
const DIAGTOOL_ADDR: &str = "127.0.0.1:9899"; // SCTP over UDP, this program
const TESTOBJECT_ADDR: &str = "127.0.0.1:9900"; // SCTP over UDP, the testobject
const SCTP_PORT: u16 = 5000; // in the SCTP header, inside of UDP, for both sides

/// How long to wait for something the test needs before giving up.
const TIMEOUT: Duration = Duration::from_secs(10);

/// Size of the receive buffer. Larger than any UDP packet (65507 bytes).
const MAX_PACKET_SIZE: usize = 65536;

/// Receive window announced to the testobject, in bytes.
const RECEIVE_WINDOW: u32 = 1024 * 1024;

// Fixed instead of random, so that the logs of several runs can be compared.
const MY_TAG: u32 = 0x11223344;
const MY_FIRST_TSN: u32 = 1000;

// Chunk types, see RFC 9260 unless noted otherwise.
pub const INIT: u8 = 1;
pub const INIT_ACK: u8 = 2;
pub const SACK: u8 = 3;
pub const HEARTBEAT: u8 = 4;
pub const HEARTBEAT_ACK: u8 = 5;
pub const ABORT: u8 = 6;
pub const COOKIE_ECHO: u8 = 10;
pub const COOKIE_ACK: u8 = 11;
pub const I_DATA: u8 = 64; // RFC 8260
pub const FORWARD_TSN: u8 = 192; // RFC 3758
pub const I_FORWARD_TSN: u8 = 194; // RFC 8260

// Parameter types inside of chunks.
const STATE_COOKIE: u16 = 7;
const SUPPORTED_EXTENSIONS: u16 = 0x8008;

/// Flags of a DATA chunk that contains a whole message, not just a fragment.
const WHOLE_MESSAGE: u8 = 3;
/// Flag of the fragment at the beginning of a message. A whole message has both flags.
const FIRST_FRAGMENT: u8 = 2;
/// Flag of the fragment at the end of a message.
const LAST_FRAGMENT: u8 = 1;

/// Bytes before the user data in an I-DATA value (TSN, SID, reserved, MID and PPID or FSN).
const PAYLOAD_OFFSET: usize = 16;

/// Fills up the text of a message to the size the test needs. No name contains it.
const FILLER: char = '.';

/// Result of a test that ran to its end.
pub enum Outcome {
    Reproduced,
    NotReproduced,
}

/// When received DATA is acknowledged. This decides what the testobject
/// has to retransmit.
#[derive(Clone, Copy)]
pub enum Sack {
    /// Not at all.
    Never,
    /// As soon as it arrives.
    Immediately,
}

/// Any SCTP chunk. `value` is everything after type, flags and length.
#[derive(Clone)]
pub struct Chunk {
    pub kind: u8,
    pub flags: u8,
    pub value: Vec<u8>,
}

impl Chunk {
    /// Creates a chunk without flags, which is what most chunks need.
    pub fn new(kind: u8, value: Vec<u8>) -> Chunk {
        let flags = 0;
        Chunk { kind, flags, value }
    }

    /// Reads a 32 bit field. Returns 0 if the chunk is too short, so that a
    /// malformed packet cannot crash the program.
    pub fn u32_at(&self, offset: usize) -> u32 {
        let bytes = self.value.get(offset..).unwrap_or_default();
        bytes.first_chunk().copied().map_or(0, u32::from_be_bytes)
    }

    /// Returns the TSN of a DATA chunk or the cumulative TSN of a SACK or a
    /// FORWARD-TSN. All of them are at the same place.
    pub fn tsn(&self) -> u32 {
        self.u32_at(0)
    }

    /// Returns the text of an I-DATA chunk.
    pub fn message_text(&self) -> String {
        self.text_from(16)
    }

    /// Returns the stream of an I-DATA chunk and the number of its message there (MID).
    fn sid_and_mid(&self) -> [u32; 2] {
        [self.u32_at(4) >> 16, self.u32_at(8)]
    }

    /// Returns the number of a fragment inside of its message (FSN). The first one has
    /// another field in this place, its number is always 0.
    fn fsn(&self) -> u32 {
        match self.flags & FIRST_FRAGMENT {
            0 => self.u32_at(12),
            _ => 0,
        }
    }

    /// Whether this chunk contains the beginning of a message, or all of it.
    fn is_first_fragment(&self) -> bool {
        self.kind == I_DATA && self.flags & FIRST_FRAGMENT != 0
    }

    /// Whether this fragment is the end of its message.
    fn is_last_fragment(&self) -> bool {
        self.flags & LAST_FRAGMENT != 0
    }

    /// Whether this is the next fragment of the same message. Fragments of other messages
    /// can be between them.
    fn continues(&self, previous: &Chunk) -> bool {
        let is_same_message = self.sid_and_mid() == previous.sid_and_mid();
        self.kind == I_DATA && is_same_message && self.fsn() == previous.fsn().wrapping_add(1)
    }

    /// Describes the text of a message or of a fragment, for the log.
    fn describe_text(&self) -> String {
        let text = self.message_text();
        match self.flags & WHOLE_MESSAGE {
            WHOLE_MESSAGE => text_and_length(&text),
            FIRST_FRAGMENT => format!("first fragment {}", text_and_length(&text)),
            LAST_FRAGMENT => format!("last fragment length={}", text.len()),
            _ => format!("fragment length={}", text.len()),
        }
    }

    /// Returns everything after the given offset as text.
    fn text_from(&self, offset: usize) -> String {
        let bytes = self.value.get(offset..).unwrap_or(&[]);
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// Describes the chunk in one line, for the log.
    fn describe(&self) -> String {
        match self.kind {
            I_DATA => {
                let ([sid, mid], fsn) = (self.sid_and_mid(), self.fsn());
                let (tsn, text) = (self.tsn(), self.describe_text());
                format!("I-DATA tsn={tsn} sid={sid} mid={mid} fsn={fsn} {text}")
            }
            INIT => "INIT".into(),
            INIT_ACK => "INIT-ACK".into(),
            SACK => format!("SACK cum_tsn={}", self.tsn()),
            HEARTBEAT => "HEARTBEAT".into(),
            HEARTBEAT_ACK => "HEARTBEAT-ACK".into(),
            ABORT => format!("ABORT {}", self.text_from(4)).trim_end().to_owned(),
            COOKIE_ECHO => "COOKIE-ECHO".into(),
            COOKIE_ACK => "COOKIE-ACK".into(),
            I_FORWARD_TSN => {
                let mut text = format!("I-FORWARD-TSN new_cum_tsn={}", self.tsn());
                for [sid, mid] in self.skipped_streams() {
                    text.push_str(&format!(" skipped sid={sid} mid={mid}"));
                }
                text
            }
            other => format!("chunk type {other}"),
        }
    }

    /// Returns the entries of an I-FORWARD-TSN: every stream with abandoned messages and
    /// the last MID to skip there.
    fn skipped_streams(&self) -> Vec<[u32; 2]> {
        let offsets = (4..self.value.len()).step_by(8);
        let entries = offsets.map(|offset| [self.u32_at(offset) >> 16, self.u32_at(offset + 4)]);
        entries.collect()
    }
}

/// Everything that can happen while the test is waiting.
enum Event {
    /// An SCTP packet has arrived.
    Packet(Vec<u8>),
    /// The testobject has reported something, one line of text.
    Report(String),
    /// The testobject has closed the control connection.
    TestobjectGone,
}

/// The SCTP endpoint and its connection to the testobject.
pub struct Diagtool {
    udp: UdpSocket,
    control: TcpStream,
    events: Receiver<Event>,
    started: Instant,
    /// All chunks received so far.
    received: Vec<Chunk>,
    /// How many of them had arrived when the test last sent something.
    received_before_send: usize,
    /// Everything the testobject has reported so far.
    reports: Vec<String>,
    peer_tag: u32,
    /// Last TSN received without a gap.
    pub peer_cum_tsn: u32,
    /// Last TSN this program has acknowledged.
    acknowledged_tsn: u32,
    sack: Sack,
    /// Whether the testobject has ended without announcing it.
    testobject_crashed: bool,
}

/// Runs a test, prints its result and turns it into the exit code.
///
/// `id` names the test. The testobject has to report the same one, so that
/// programs of different tests are not mixed up.
pub fn run(id: &str, test: fn(&mut Diagtool) -> Result<Outcome, String>) -> ExitCode {
    match start_and_test(id, test) {
        Ok(Outcome::Reproduced) => {
            println!("RESULT: REPRODUCED");
            ExitCode::from(0)
        }
        Ok(Outcome::NotReproduced) => {
            println!("RESULT: NOT REPRODUCED");
            ExitCode::from(1)
        }
        Err(error) => {
            println!("RESULT: ERROR, {error}");
            ExitCode::from(2)
        }
    }
}

/// Runs the test and aborts the association afterwards, even if the test has
/// failed. The testobject ends when it receives the ABORT.
fn start_and_test(
    id: &str,
    test: fn(&mut Diagtool) -> Result<Outcome, String>,
) -> Result<Outcome, String> {
    let mut diagtool = Diagtool::start(id)?;
    let outcome = test(&mut diagtool);
    // It does not matter if this fails: the testobject may have ended already.
    let _ = diagtool.send(&[&Chunk::new(ABORT, vec![])]);
    outcome
}

impl Diagtool {
    /// Opens the sockets and waits until the testobject has connected.
    fn start(id: &str) -> Result<Diagtool, String> {
        let udp = UdpSocket::bind(DIAGTOOL_ADDR).map_err(text)?;
        // From now on, the system discards packets from any other address.
        udp.connect(TESTOBJECT_ADDR).map_err(text)?;
        let listener = TcpListener::bind(CONTROL_ADDR).map_err(text)?;
        println!("waiting for the testobject on {CONTROL_ADDR}");
        let (control, _) = listener.accept().map_err(text)?;
        control.set_nodelay(true).map_err(text)?;

        // One thread per socket puts everything that arrives into one queue.
        let (sender, events) = channel();
        let packet_sender = sender.clone();
        let packet_socket = udp.try_clone().map_err(text)?;
        let report_socket = control.try_clone().map_err(text)?;
        thread::spawn(move || receive_packets(&packet_socket, &packet_sender));
        thread::spawn(move || receive_reports(report_socket, &sender));

        let mut diagtool = Diagtool {
            udp,
            control,
            events,
            started: Instant::now(),
            received: vec![],
            received_before_send: 0,
            reports: vec![],
            peer_tag: 0,
            peer_cum_tsn: 0,
            acknowledged_tsn: 0,
            sack: Sack::Immediately,
            testobject_crashed: false,
        };
        diagtool.wait_report(&[&format!("test {id}")])?;
        Ok(diagtool)
    }

    /// Establishes the association as SCTP client. `extensions` are the chunk
    /// types to announce, because the testobject only uses them if announced.
    pub fn connect(&mut self, streams: u16, extensions: &[u8]) -> Result<(), String> {
        let mut init = [
            &MY_TAG.to_be_bytes()[..],
            &RECEIVE_WINDOW.to_be_bytes(),
            &streams.to_be_bytes(), // outgoing
            &streams.to_be_bytes(), // incoming
            &MY_FIRST_TSN.to_be_bytes(),
        ]
        .concat();
        init.extend(parameter(SUPPORTED_EXTENSIONS, extensions)?);
        self.send(&[&Chunk::new(INIT, init)])?;

        let init_ack = self.wait_chunk("INIT-ACK", |c| c.kind == INIT_ACK)?;
        self.peer_tag = init_ack.u32_at(0);
        self.peer_cum_tsn = init_ack.u32_at(12).wrapping_sub(1);
        self.acknowledged_tsn = self.peer_cum_tsn;
        let parameters = init_ack.value.get(16..).unwrap_or(&[]);
        let cookie = find_parameter(parameters, STATE_COOKIE).ok_or("INIT-ACK without cookie")?;

        self.send(&[&Chunk::new(COOKIE_ECHO, cookie)])?;
        self.wait_chunk("COOKIE-ACK", |c| c.kind == COOKIE_ACK)?;
        Ok(())
    }

    /// Selects when received DATA is acknowledged from now on. If this includes
    /// what has already arrived, it is acknowledged immediately.
    pub fn set_sack(&mut self, sack: Sack) -> Result<(), String> {
        self.sack = sack;
        let catch_up = !matches!(sack, Sack::Never);
        if catch_up && self.acknowledged_tsn != self.peer_cum_tsn {
            self.send_sack()?;
        }
        Ok(())
    }

    /// Acknowledges all DATA received so far.
    fn send_sack(&mut self) -> Result<(), String> {
        let no_gaps_or_duplicates = 0;
        let fields = [self.peer_cum_tsn, RECEIVE_WINDOW, no_gaps_or_duplicates];
        let value = fields.map(u32::to_be_bytes).concat();
        self.acknowledged_tsn = self.peer_cum_tsn;
        self.transmit(&[&Chunk::new(SACK, value)])
    }

    /// Acknowledges everything up to this TSN, but not what has arrived after it, like a
    /// SACK that was sent earlier and is late.
    pub fn send_sack_up_to(&mut self, tsn: u32) -> Result<(), String> {
        let no_gaps_or_duplicates = 0;
        let fields = [tsn, RECEIVE_WINDOW, no_gaps_or_duplicates];
        let value = fields.map(u32::to_be_bytes).concat();
        self.acknowledged_tsn = tsn;
        self.transmit(&[&Chunk::new(SACK, value)])
    }

    /// Sends the chunks in one packet. Later waits only consider what arrives
    /// from now on.
    pub fn send(&mut self, chunks: &[&Chunk]) -> Result<(), String> {
        self.received_before_send = self.received.len();
        self.transmit(chunks)
    }

    /// Builds the packet and hands it to the UDP socket. Also used for
    /// automatic answers, which do not influence what `wait_chunk` considers.
    fn transmit(&mut self, chunks: &[&Chunk]) -> Result<(), String> {
        let mut packet = [SCTP_PORT.to_be_bytes(), SCTP_PORT.to_be_bytes()].concat();
        packet.extend(self.peer_tag.to_be_bytes());
        packet.extend([0; 4]); // checksum, filled in below
        for chunk in chunks {
            self.log("->", &chunk.describe());
            packet.extend([chunk.kind, chunk.flags]);
            packet.extend(length_field(&chunk.value)?);
            packet.extend(&chunk.value);
            packet.resize(packet.len().next_multiple_of(4), 0); // padding
        }
        let checksum = crc32c(&packet);
        packet[8..12].copy_from_slice(&checksum.to_le_bytes());
        self.udp.send(&packet).map_err(text)?;
        Ok(())
    }

    /// Waits for a chunk the test needs. It is an error if there is none in time.
    /// Chunks that have arrived since the test last sent something count, too.
    pub fn wait_chunk(
        &mut self,
        what: &str,
        matches: impl FnMut(&Chunk) -> bool,
    ) -> Result<Chunk, String> {
        let found = self.find_chunk(self.received_before_send, TIMEOUT, matches)?;
        found.ok_or(format!("timeout, no {what}"))
    }

    /// Looks for a chunk, first among those that have already been received,
    /// without the first `skip` ones. Returns `None` if there is no such chunk
    /// within the given time.
    fn find_chunk(
        &mut self,
        skip: usize,
        time: Duration,
        mut matches: impl FnMut(&Chunk) -> bool,
    ) -> Result<Option<Chunk>, String> {
        let deadline = Instant::now() + time;
        let mut checked = skip; // number of received chunks already looked at
        let mut found = None;
        let mut time_left = true;
        while found.is_none() && time_left {
            let new_chunks = &self.received[checked..];
            found = new_chunks.iter().find(|c| matches(c)).cloned();
            checked = self.received.len();
            if found.is_none() {
                time_left = self.process_event(deadline)?;
            }
        }
        Ok(found)
    }

    /// Returns the TSN of the first fragment, given the TSN of the last one.
    fn first_tsn(&self, last_tsn: u32) -> Result<u32, String> {
        let mut chunks = self.received.iter().filter(|c| c.is_first_fragment());
        let is_end = |(tsn, _)| tsn == last_tsn;
        let first = chunks.find(|c| message_end(&self.received, c).is_some_and(is_end));
        Ok(first.ok_or("no message ends with this TSN")?.tsn())
    }

    /// Waits for all fragments and returns the last TSN. A shorter message with the same
    /// name does not count, even if its last fragment has arrived.
    pub fn wait_sized_message(&mut self, name: &str, length: usize) -> Result<u32, String> {
        let find = |d: &Diagtool| find_message(&d.received, name, length);
        let what = format!("complete message \"{name}\" length={length}");
        self.observe_until(&what, |d| find(d).is_some())?;
        find(self).ok_or(format!("no {what}"))
    }

    /// Whether the testobject has crashed so far.
    pub fn has_crashed(&self) -> bool {
        self.testobject_crashed
    }

    /// Waits until the first fragment of a message has been retransmitted `times` times.
    /// The test knows the message by the TSN of its last fragment.
    pub fn wait_retransmissions(&mut self, last_tsn: u32, times: u32) -> Result<(), String> {
        let tsn = self.first_tsn(last_tsn)?;
        let mut copies = 0; // including the original
        let retransmission = self.find_chunk(0, TIMEOUT, |c| {
            if c.kind == I_DATA && c.tsn() == tsn {
                copies += 1;
            }
            copies > times
        })?;
        retransmission.ok_or("timeout, no retransmission")?;
        Ok(())
    }

    /// Waits for a report of the testobject that starts with one of the given
    /// texts. Considers all reports since the program was started.
    pub fn wait_report(&mut self, starts: &[&str]) -> Result<String, String> {
        let deadline = Instant::now() + TIMEOUT;
        let mut found = None;
        let mut time_left = true;
        while found.is_none() && time_left {
            let is_wanted = |r: &&String| starts.iter().any(|s| r.starts_with(s));
            found = self.reports.iter().find(is_wanted).cloned();
            if found.is_none() {
                time_left = self.process_event(deadline)?;
            }
        }
        found.ok_or(format!("timeout, no report {starts:?}"))
    }

    /// Continues when the testobject has arrived at the same point. This way
    /// both programs stay in step without fixed delays.
    pub fn sync(&mut self, name: &str) -> Result<(), String> {
        writeln!(self.control, "sync {name}").map_err(text)?;
        self.wait_report(&[&format!("sync {name}")])?;
        Ok(())
    }

    /// Observes the testobject until it sends a HEARTBEAT, or until `is_decided` returns
    /// true.
    ///
    /// An SCTP implementation sends a HEARTBEAT when it has not sent anything else for
    /// some time. This shows that it had nothing to send, without a fixed time to wait
    /// for.
    pub fn observe_until_heartbeat(
        &mut self,
        is_decided: impl Fn(&Diagtool) -> bool,
    ) -> Result<(), String> {
        let start = self.received.len();
        let is_idle = |d: &Diagtool| d.received[start..].iter().any(|c| c.kind == HEARTBEAT);
        self.observe_until("HEARTBEAT", |d| is_decided(d) || is_idle(d))
    }

    /// Handles everything that arrives until `is_over` returns true. It is an error if this
    /// does not happen in time. `event` is for the error message.
    fn observe_until(
        &mut self,
        event: &str,
        is_over: impl Fn(&Diagtool) -> bool,
    ) -> Result<(), String> {
        match self.observe(TIMEOUT, is_over)? {
            true => Ok(()),
            false => Err(format!("timeout, no {event}")),
        }
    }

    /// Handles everything that arrives until `is_over` returns true. Returns false if
    /// this does not happen within the given time.
    fn observe(
        &mut self,
        time: Duration,
        is_over: impl Fn(&Diagtool) -> bool,
    ) -> Result<bool, String> {
        let deadline = Instant::now() + time;
        let mut time_left = true;
        while time_left && !is_over(self) {
            let event = self.process_event(deadline);
            // The end of the testobject is an error, unless the test looks for it.
            if !is_over(self) {
                time_left = event?;
            }
        }
        Ok(time_left)
    }

    /// Waits for the next packet or report and handles it. Returns false if there
    /// is none before the deadline.
    ///
    /// What is already in the queue is handled even after the deadline. Otherwise
    /// a busy computer could be mistaken for a silent testobject.
    fn process_event(&mut self, deadline: Instant) -> Result<bool, String> {
        let time_left = deadline.saturating_duration_since(Instant::now());
        match self.events.recv_timeout(time_left) {
            Ok(Event::Packet(packet)) => self.handle_packet(&packet)?,
            Ok(Event::Report(line)) => {
                self.log("  ", &format!("testobject: {line}"));
                self.reports.push(line);
            }
            Ok(Event::TestobjectGone) => {
                // It would have reported any other reason to end.
                let announced = |r: &String| r.starts_with("exit") || r == "association ended";
                if self.reports.last().is_some_and(announced) {
                    return Err("the testobject has exited".into());
                }
                self.testobject_crashed = true;
                return Err("the testobject has crashed".into());
            }
            Err(_) => return Ok(false),
        }
        Ok(true)
    }

    /// Stores the chunks of a packet for the test and answers HEARTBEAT and DATA,
    /// because the testobject would otherwise give up the association.
    fn handle_packet(&mut self, packet: &[u8]) -> Result<(), String> {
        if packet.len() >= MAX_PACKET_SIZE {
            return Err("received a packet that does not fit into the buffer".into());
        }
        let chunks = parse_chunks(packet);
        let previous = self.peer_cum_tsn;
        for chunk in &chunks {
            self.log("<-", &chunk.describe());
            if chunk.kind == HEARTBEAT {
                self.transmit(&[&Chunk::new(HEARTBEAT_ACK, chunk.value.clone())])?;
            }
            if chunk.kind == I_DATA {
                self.take_tsn(chunk);
            }
            if chunk.kind == I_FORWARD_TSN {
                self.skip_to(chunk.tsn());
            }
        }
        let has_new_data = self.peer_cum_tsn != previous;
        match self.sack {
            Sack::Immediately if has_new_data => self.send_sack()?,
            _ => {}
        }
        self.received.extend(chunks);
        Ok(())
    }

    /// Remembers that a DATA chunk has arrived. One after a gap does not count, the
    /// testobject has to send it again.
    fn take_tsn(&mut self, data: &Chunk) {
        if data.tsn() == self.peer_cum_tsn.wrapping_add(1) {
            self.peer_cum_tsn = data.tsn();
        }
    }

    /// Continues after the given TSN. With FORWARD-TSN, the testobject says that it
    /// has abandoned what is missing.
    fn skip_to(&mut self, tsn: u32) {
        let is_newer = tsn.wrapping_sub(self.peer_cum_tsn) < u32::MAX / 2;
        if is_newer {
            self.peer_cum_tsn = tsn;
        }
    }

    /// Prints one line with the time since the testobject has connected.
    fn log(&self, direction: &str, text: &str) {
        let time = self.started.elapsed().as_secs_f64() * 1000.0;
        println!("{time:9.3} ms {direction} {text}");
    }
}

/// Finds a complete message of the expected length. Several messages can have the same
/// name when the testobject sends it repeatedly.
fn find_message(chunks: &[Chunk], name: &str, length: usize) -> Option<u32> {
    for first in chunks.iter().filter(|c| c.is_first_fragment()) {
        if name_of_message(chunks, first).as_deref() == Some(name)
            && let Some((tsn, bytes)) = message_end(chunks, first)
            && bytes == length
        {
            return Some(tsn);
        }
    }
    None
}

/// Returns the last TSN and the total payload length, without joining the fragments.
fn message_end(chunks: &[Chunk], first: &Chunk) -> Option<(u32, usize)> {
    let mut fragment = first;
    let mut length = fragment.value.len().checked_sub(PAYLOAD_OFFSET)?;
    while !fragment.is_last_fragment() {
        fragment = fragment_after(chunks, fragment)?;
        length += fragment.value.len().checked_sub(PAYLOAD_OFFSET)?;
    }
    Some((fragment.tsn(), length))
}

/// Only the beginning is needed to recognize a send. The first fragment can be so
/// short that it cuts the name.
fn name_of_message(chunks: &[Chunk], first: &Chunk) -> Option<String> {
    let mut fragment = first;
    let mut text = first.message_text();
    while !text.contains(FILLER) && !fragment.is_last_fragment() {
        fragment = fragment_after(chunks, fragment)?;
        text.push_str(&fragment.message_text());
    }
    Some(text.trim_end_matches(FILLER).to_owned())
}

/// Returns the next fragment of the same message, if it has arrived.
fn fragment_after<'a>(chunks: &'a [Chunk], fragment: &Chunk) -> Option<&'a Chunk> {
    chunks
        .iter()
        .find(|c| c.continues(fragment) && !c.is_first_fragment())
}

/// Thread that queues all packets. Ends when the socket reports an error, which
/// happens after the testobject has exited.
fn receive_packets(socket: &UdpSocket, events: &Sender<Event>) {
    let mut buffer = [0; MAX_PACKET_SIZE];
    while let Ok(length) = socket.recv(&mut buffer) {
        // Sending only fails when the program is about to end.
        let _ = events.send(Event::Packet(buffer[..length].to_vec()));
    }
}

/// Thread that queues all reports. Ends when the testobject closes the
/// connection.
fn receive_reports(control: TcpStream, events: &Sender<Event>) {
    for line in BufReader::new(control).lines().map_while(Result::ok) {
        let _ = events.send(Event::Report(line));
    }
    let _ = events.send(Event::TestobjectGone);
}

/// Describes a text by its beginning and its length, without what only fills it up.
fn text_and_length(text: &str) -> String {
    let beginning = text.trim_end_matches(FILLER);
    format!("\"{beginning}\" length={}", text.len())
}

/// Turns an error of the standard library into text.
fn text(error: std::io::Error) -> String {
    error.to_string()
}

/// Splits a packet into its chunks. Stops at the first malformed one.
fn parse_chunks(packet: &[u8]) -> Vec<Chunk> {
    let mut chunks = vec![];
    let mut rest = packet.get(12..).unwrap_or(&[]); // after the common header
    while let [kind, flags, high, low, ..] = *rest {
        let length = usize::from(u16::from_be_bytes([high, low]));
        let Some(value) = rest.get(4..length) else {
            break;
        };
        let value = value.to_vec();
        chunks.push(Chunk { kind, flags, value });
        rest = rest.get(length.next_multiple_of(4)..).unwrap_or(&[]);
    }
    chunks
}

/// Builds a parameter, the format of optional fields inside of chunks.
fn parameter(kind: u16, value: &[u8]) -> Result<Vec<u8>, String> {
    Ok([&kind.to_be_bytes()[..], &length_field(value)?, value].concat())
}

/// Returns the value of the first parameter of the wanted type, if there is one.
fn find_parameter(parameters: &[u8], wanted: u16) -> Option<Vec<u8>> {
    let mut rest = parameters;
    while let [kind_high, kind_low, high, low, ..] = *rest {
        let length = usize::from(u16::from_be_bytes([high, low]));
        let value = rest.get(4..length)?;
        if u16::from_be_bytes([kind_high, kind_low]) == wanted {
            return Some(value.to_vec());
        }
        rest = rest.get(length.next_multiple_of(4)..)?;
    }
    None
}

/// Returns the length field of a chunk or parameter. It includes the 4 bytes of
/// the header, and it is an error if the length does not fit into 16 bits.
fn length_field(value: &[u8]) -> Result<[u8; 2], String> {
    match u16::try_from(value.len() + 4) {
        Ok(length) => Ok(length.to_be_bytes()),
        Err(_) => Err("chunk or parameter too long".into()),
    }
}

/// Calculates the checksum every SCTP packet needs (CRC32c, see RFC 9260).
fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = !0;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let lowest_bit_set = crc & 1 == 1;
            crc >>= 1;
            if lowest_bit_set {
                crc ^= 0x82f63b78; // the polynomial of CRC32c, bits reversed
            }
        }
    }
    !crc
}
