// SPDX-License-Identifier: MIT OR Apache-2.0

//! A minimal SCTP endpoint over UDP that sends exactly what the test asks for. It
//! only talks to this computer and uses nothing but the Rust standard library.
//!
//! The tests share this code, but every one only contains the parts it needs.
//!
//! Automatic behavior is limited to the handshake, HEARTBEAT-ACKs and an ABORT at
//! the end. There are no retransmissions, because nothing gets lost on the loopback
//! interface.

use std::io::{BufRead, BufReader};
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
pub const DATA: u8 = 0;
pub const INIT: u8 = 1;
pub const INIT_ACK: u8 = 2;
pub const SACK: u8 = 3;
pub const HEARTBEAT: u8 = 4;
pub const HEARTBEAT_ACK: u8 = 5;
pub const ABORT: u8 = 6;
pub const COOKIE_ECHO: u8 = 10;
pub const COOKIE_ACK: u8 = 11;
pub const RE_CONFIG: u8 = 130; // RFC 6525

// Parameter types inside of chunks.
const STATE_COOKIE: u16 = 7;
const OUTGOING_STREAM_RESET: u16 = 13;
const RESET_RESPONSE: u16 = 16;
const SUPPORTED_EXTENSIONS: u16 = 0x8008;

/// Flags of a DATA chunk that contains a whole message, not just a fragment.
const WHOLE_MESSAGE: u8 = 3;
/// Flag of a DATA chunk whose message does not wait for others. Its SSN has no meaning.
const UNORDERED: u8 = 4;

/// Result of a test that ran to its end.
pub enum Outcome {
    Reproduced,
    NotReproduced,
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

    /// Reads complete pairs of 16-bit fields in network byte order.
    fn pairs_from(&self, offset: usize) -> impl Iterator<Item = [u16; 2]> {
        let bytes = self.value.get(offset..).unwrap_or_default();
        let (pairs, _) = bytes.as_chunks::<4>();
        pairs
            .iter()
            .map(|&[a, b, c, d]| [u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])])
    }

    /// Returns the TSN of a DATA chunk or the cumulative TSN of a SACK. Both are at
    /// the same place.
    pub fn tsn(&self) -> u32 {
        self.u32_at(0)
    }

    /// Returns the stream of a DATA chunk and its sequence number there.
    fn sid_and_ssn(&self) -> [u16; 2] {
        let both = self.u32_at(4);
        [(both >> 16) as u16, both as u16]
    }

    /// Whether this is the answer to a stream reset, and not a request for one.
    fn is_reset_response(&self) -> bool {
        self.kind == RE_CONFIG && self.value.starts_with(&RESET_RESPONSE.to_be_bytes())
    }

    /// Returns everything after the given offset as text.
    fn text_from(&self, offset: usize) -> String {
        let bytes = self.value.get(offset..).unwrap_or(&[]);
        String::from_utf8_lossy(bytes).into_owned()
    }

    /// Describes the chunk in one line, for the log.
    fn describe(&self) -> String {
        match self.kind {
            DATA if self.flags & UNORDERED != 0 => {
                let [sid, _] = self.sid_and_ssn();
                let (tsn, text) = (self.tsn(), self.text_from(12));
                format!("DATA tsn={tsn} sid={sid} unordered \"{text}\"")
            }
            DATA => {
                let [sid, ssn] = self.sid_and_ssn();
                let (tsn, text) = (self.tsn(), self.text_from(12));
                format!("DATA tsn={tsn} sid={sid} ssn={ssn} \"{text}\"")
            }
            INIT => "INIT".into(),
            INIT_ACK => "INIT-ACK".into(),
            SACK => match self.text_of_gaps() {
                gaps if gaps.is_empty() => format!("SACK cum_tsn={}", self.tsn()),
                gaps => format!("SACK cum_tsn={} received after a gap={gaps}", self.tsn()),
            },
            HEARTBEAT => "HEARTBEAT".into(),
            HEARTBEAT_ACK => "HEARTBEAT-ACK".into(),
            ABORT => format!("ABORT {}", self.text_from(4)).trim_end().to_owned(),
            COOKIE_ECHO => "COOKIE-ECHO".into(),
            COOKIE_ACK => "COOKIE-ACK".into(),
            RE_CONFIG => {
                let (request, detail) = (self.u32_at(4), self.u32_at(8));
                match self.is_reset_response() {
                    true => format!("RE-CONFIG response request={request} result={detail}"),
                    false => format!("RE-CONFIG reset request={request}"),
                }
            }
            other => format!("chunk type {other}"),
        }
    }

    /// Reads the gap acknowledgement blocks of a SACK, up to the list of duplicate TSNs.
    fn gap_blocks(&self) -> impl Iterator<Item = [u16; 2]> {
        let number_of_gaps = (self.u32_at(8) >> 16) as usize;
        self.pairs_from(12).take(number_of_gaps)
    }

    /// Lists the TSNs a SACK reports as received after a gap, for the log.
    fn text_of_gaps(&self) -> String {
        let blocks = self.gap_blocks().map(|[first, last]| {
            let tsn = |offset| self.tsn().wrapping_add(u32::from(offset));
            format!("{}-{}", tsn(first), tsn(last))
        });
        blocks.collect::<Vec<_>>().join(",")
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
    events: Receiver<Event>,
    started: Instant,
    /// All chunks received so far.
    received: Vec<Chunk>,
    /// How many of them had arrived when the test last sent something.
    received_before_send: usize,
    /// Everything the testobject has reported so far.
    reports: Vec<String>,
    peer_tag: u32,
    next_tsn: u32,
    next_request: u32,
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

        // One thread per socket puts everything that arrives into one queue.
        let (sender, events) = channel();
        let packet_sender = sender.clone();
        let packet_socket = udp.try_clone().map_err(text)?;
        thread::spawn(move || receive_packets(&packet_socket, &packet_sender));
        thread::spawn(move || receive_reports(control, &sender));

        let mut diagtool = Diagtool {
            udp,
            events,
            started: Instant::now(),
            received: vec![],
            received_before_send: 0,
            reports: vec![],
            peer_tag: 0,
            next_tsn: MY_FIRST_TSN,
            next_request: MY_FIRST_TSN,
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
        let parameters = init_ack.value.get(16..).unwrap_or(&[]);
        let cookie = find_parameter(parameters, STATE_COOKIE).ok_or("INIT-ACK without cookie")?;

        self.send(&[&Chunk::new(COOKIE_ECHO, cookie)])?;
        self.wait_chunk("COOKIE-ACK", |c| c.kind == COOKIE_ACK)?;
        Ok(())
    }

    /// Creates a DATA chunk with the next TSN, but does not send it. This way a
    /// test can hold a message back or change the order.
    pub fn data(&mut self, sid: u16, ssn: u16, text: &str) -> Chunk {
        let tsn = self.next_tsn;
        self.next_tsn += 1;
        let value = [
            &tsn.to_be_bytes()[..],
            &sid.to_be_bytes(),
            &ssn.to_be_bytes(),
            &[0; 4], // payload protocol identifier, not used
            text.as_bytes(),
        ]
        .concat();
        let (kind, flags) = (DATA, WHOLE_MESSAGE);
        Chunk { kind, flags, value }
    }

    /// Like `data`, but creates an unordered message. The receiver does not look at its
    /// SSN and delivers it without waiting for other messages of the stream.
    pub fn unordered_data(&mut self, sid: u16, text: &str) -> Chunk {
        let mut chunk = self.data(sid, 0, text);
        chunk.flags |= UNORDERED;
        chunk
    }

    /// Tells the testobject that the given streams of this program start again
    /// with SSN 0 after `last_tsn`. Returns the number of the request, which is
    /// needed to recognize the answer.
    pub fn send_stream_reset(&mut self, sids: &[u16], last_tsn: u32) -> Result<u32, String> {
        let request = self.next_request;
        self.next_request += 1;
        let mut value = [request, 0, last_tsn].map(u32::to_be_bytes).concat();
        for sid in sids {
            value.extend(sid.to_be_bytes());
        }
        let reset = parameter(OUTGOING_STREAM_RESET, &value)?;
        self.send(&[&Chunk::new(RE_CONFIG, reset)])?;
        Ok(request)
    }

    /// Waits for the answer to a stream reset and returns its result code.
    pub fn wait_stream_reset_result(&mut self, request: u32) -> Result<u32, String> {
        let response = self.wait_chunk("answer to the stream reset", |c| {
            c.is_reset_response() && c.u32_at(4) == request
        })?;
        Ok(response.u32_at(8))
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

    /// Waits until the testobject has acknowledged everything up to `tsn`.
    pub fn wait_sack(&mut self, tsn: u32) -> Result<(), String> {
        self.wait_chunk("SACK", |c| c.kind == SACK && c.tsn() >= tsn)?;
        Ok(())
    }

    /// Whether the application has received the message with this text so far.
    pub fn was_delivered(&self, text: &str) -> bool {
        let report = delivery_report(text);
        self.reports.iter().any(|r| r.starts_with(&report))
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

    /// Observes the testobject until its application has received the message with this
    /// text, or until `is_decided` returns true.
    pub fn observe_until_delivery(
        &mut self,
        text: &str,
        is_decided: impl Fn(&Diagtool) -> bool,
    ) -> Result<(), String> {
        self.observe_until(&format!("delivery of \"{text}\""), |d| {
            is_decided(d) || d.was_delivered(text)
        })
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
            time_left = self.process_event(deadline)?;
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
                return Err("the testobject has ended".into());
            }
            Err(_) => return Ok(false),
        }
        Ok(true)
    }

    /// Stores the chunks of a packet for the test and answers HEARTBEAT, because the
    /// testobject would otherwise give up the association.
    fn handle_packet(&mut self, packet: &[u8]) -> Result<(), String> {
        if packet.len() >= MAX_PACKET_SIZE {
            return Err("received a packet that does not fit into the buffer".into());
        }
        let chunks = parse_chunks(packet);
        for chunk in &chunks {
            self.log("<-", &chunk.describe());
            if chunk.kind == HEARTBEAT {
                self.transmit(&[&Chunk::new(HEARTBEAT_ACK, chunk.value.clone())])?;
            }
        }
        self.received.extend(chunks);
        Ok(())
    }

    /// Prints one line with the time since the testobject has connected.
    fn log(&self, direction: &str, text: &str) {
        let time = self.started.elapsed().as_secs_f64() * 1000.0;
        println!("{time:9.3} ms {direction} {text}");
    }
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

/// Returns how the testobject reports that its application received a message.
fn delivery_report(text: &str) -> String {
    format!("received \"{text}\"")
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
