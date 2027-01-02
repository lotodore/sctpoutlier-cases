// SPDX-License-Identifier: MIT OR Apache-2.0

//! An SCTP server based on dcsctp. It only talks to 127.0.0.1 and reports to the
//! diagtool what the application sees. The tests share this code, but every one
//! only contains the parts it needs.
//!
//! dcsctp does not open any network sockets, has no threads and no clock.
//! `process_event` hands it the packets of the diagtool and the current time, and
//! `handle_socket_events` sends the packets that dcsctp has created.

use bytes::{Bytes, BytesMut};
use dcsctp::api::{
    DcSctpSocket, Message, Options, PpId, SendOptions, SocketEvent, SocketTime, StreamId,
};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

// Addresses. All of them are local, nothing leaves this computer. The SCTP port is
// 5000, the default of dcsctp.
const CONTROL_ADDR: &str = "127.0.0.1:9898"; // TCP, connection to the diagtool
const DIAGTOOL_ADDR: &str = "127.0.0.1:9899"; // SCTP over UDP, the diagtool
const TESTOBJECT_ADDR: &str = "127.0.0.1:9900"; // SCTP over UDP, this program

/// Size of the receive buffer. Larger than any UDP packet (65507 bytes).
const MAX_PACKET_SIZE: usize = 65536;

/// Everything the program waits for, except for the timers of dcsctp.
enum Event {
    /// An SCTP packet has arrived.
    Packet(Bytes),
    /// The diagtool has sent a line of text, see `sync_with_diagtool`.
    Line(String),
    /// The diagtool has closed the control connection.
    DiagtoolGone,
}

/// The SCTP server and its connection to the diagtool.
pub struct Testobject {
    socket: Box<dyn DcSctpSocket>,
    udp: UdpSocket,
    control: TcpStream,
    events: Receiver<Event>,
    /// The time of dcsctp starts here.
    started: Instant,
    /// Received messages the application has not looked at yet.
    messages: VecDeque<Message>,
    /// Received lines the test has not looked at yet.
    lines: VecDeque<String>,
    connected: bool,
    association_ended: bool,
    diagtool_gone: bool,
}

impl Testobject {
    /// Connects to the diagtool, which has to be started first, and waits until it
    /// has established the association.
    ///
    /// The diagtool starts as soon as it receives the id. It compares the id with
    /// its own one, so that programs of different tests are not mixed up.
    pub fn start(id: &str, options: &Options) -> Result<Testobject, String> {
        let control = TcpStream::connect(CONTROL_ADDR)
            .map_err(|error| format!("{error}, is the diagtool running?"))?;
        // Send every line immediately, the diagtool is waiting for it.
        control.set_nodelay(true).map_err(text)?;
        let udp = UdpSocket::bind(TESTOBJECT_ADDR).map_err(text)?;
        // From now on, the system discards packets from any other address.
        udp.connect(DIAGTOOL_ADDR).map_err(text)?;

        // One thread per socket puts everything that arrives into one queue.
        let (sender, events) = channel();
        let packet_sender = sender.clone();
        let packet_socket = udp.try_clone().map_err(text)?;
        let receiving_socket = control.try_clone().map_err(text)?;
        thread::spawn(move || receive_packets(&packet_socket, &packet_sender));
        thread::spawn(move || receive_lines(receiving_socket, &sender));

        let mut testobject = Testobject {
            socket: dcsctp::new_socket("testobject", options),
            udp,
            control,
            events,
            started: Instant::now(),
            messages: VecDeque::new(),
            lines: VecDeque::new(),
            connected: false,
            association_ended: false,
            diagtool_gone: false,
        };
        testobject.report(&format!("test {id}"));
        while !testobject.connected {
            testobject.wait()?;
        }
        Ok(testobject)
    }

    /// Reports every message the application receives until the association ends.
    pub fn report_messages(&mut self) {
        while !self.association_ended && !self.diagtool_gone {
            self.report_received_messages();
            self.process_event();
        }
        self.report_received_messages();
        self.report("association ended");
    }

    /// Reports the messages that have arrived so far. dcsctp does not provide their
    /// sequence numbers (SSN).
    fn report_received_messages(&mut self) {
        while let Some(message) = self.messages.pop_front() {
            let text = String::from_utf8_lossy(&message.payload);
            self.report(&format!("received \"{text}\" sid={}", message.stream_id));
        }
    }

    /// Sends a text as one message.
    pub fn send_message(&mut self, sid: u16, text: impl Into<Bytes>) -> Result<(), String> {
        self.send_with_options(sid, text, &SendOptions::default())
    }

    /// Sends a text as one message with a limited lifetime. When this time has passed,
    /// dcsctp abandons the message instead of retransmitting it (partial reliability,
    /// RFC 3758).
    pub fn send_expiring_message(
        &mut self,
        sid: u16,
        text: impl Into<Bytes>,
        lifetime: Duration,
    ) -> Result<(), String> {
        let options = SendOptions {
            lifetime: Some(lifetime),
            ..SendOptions::default()
        };
        self.send_with_options(sid, text, &options)
    }

    /// Hands a message to dcsctp and sends the packets that result from it.
    fn send_with_options(
        &mut self,
        sid: u16,
        text: impl Into<Bytes>,
        options: &SendOptions,
    ) -> Result<(), String> {
        let message = Message::new(StreamId(sid), PpId(0), text.into());
        self.socket.advance_time(self.now());
        let result = self.socket.send(message, options);
        self.handle_socket_events();
        result.map_err(|error| error.to_string())
    }

    /// Continues when the diagtool has arrived at the same point. This way both
    /// programs stay in step without fixed delays.
    pub fn sync_with_diagtool(&mut self, name: &str) -> Result<(), String> {
        let expected = format!("sync {name}");
        self.report(&expected);
        while self.lines.is_empty() {
            self.wait()?;
        }
        if self.lines.pop_front() != Some(expected) {
            return Err("the diagtool is at a different sync point".into());
        }
        Ok(())
    }

    /// Sends one line to the diagtool. It appears in the log of the diagtool.
    ///
    /// An error is ignored: the diagtool has ended then, which is normal after the
    /// last step of a test. `receive_lines` notices it as well.
    fn report(&mut self, line: &str) {
        let _ = writeln!(self.control, "{line}");
    }

    /// Waits until something happens. Fails if that is pointless, because the
    /// diagtool has already ended.
    fn wait(&mut self) -> Result<(), String> {
        if self.diagtool_gone {
            return Err("the diagtool has ended the test".into());
        }
        self.process_event();
        Ok(())
    }

    /// Waits for the next packet or line, or until a timer of dcsctp expires.
    fn process_event(&mut self) {
        let next_timer = self.socket.poll_timeout() - self.now();
        let event = self.events.recv_timeout(next_timer);
        // Also handles the timers that have expired.
        self.socket.advance_time(self.now());
        match event {
            Ok(Event::Packet(packet)) => self.socket.handle_input(packet),
            Ok(Event::Line(line)) => self.lines.push_back(line),
            Ok(Event::DiagtoolGone) => self.diagtool_gone = true,
            Err(_) => {} // nothing except the timers
        }
        self.handle_socket_events();
    }

    /// Sends the packets that dcsctp has created and stores everything the
    /// application needs to know.
    fn handle_socket_events(&mut self) {
        while let Some(event) = self.socket.poll_event() {
            match event {
                // An error is ignored: the packet is lost then, and SCTP has to
                // cope with lost packets anyway.
                SocketEvent::SendPacket(packet) => drop(self.udp.send(&packet)),
                SocketEvent::OnConnected() => self.connected = true,
                SocketEvent::OnClosed() | SocketEvent::OnAborted(..) => {
                    self.association_ended = true;
                }
                SocketEvent::OnError(kind, text) => eprintln!("dcsctp: {kind:?}, {text}"),
                _ => {}
            }
        }
        while let Some(message) = self.socket.get_next_message() {
            self.messages.push_back(message);
        }
    }

    /// The current time in the form dcsctp needs.
    fn now(&self) -> SocketTime {
        SocketTime::zero() + self.started.elapsed()
    }
}

impl Drop for Testobject {
    /// Tells the diagtool that the program is about to end, so that it does not
    /// mistake the end for a crash.
    fn drop(&mut self) {
        if !thread::panicking() {
            self.report("exit");
        }
    }
}

/// Thread that queues all packets. Ends when the socket reports an error, which
/// happens after the diagtool has exited.
fn receive_packets(socket: &UdpSocket, events: &Sender<Event>) {
    let mut buffer = [0; MAX_PACKET_SIZE];
    while let Ok(length) = socket.recv(&mut buffer) {
        // Sending only fails when the program is about to end.
        let packet = Bytes::copy_from_slice(&buffer[..length]);
        let _ = events.send(Event::Packet(packet));
    }
}

/// Thread that queues all lines of the diagtool. Ends when the diagtool closes the
/// connection.
fn receive_lines(control: TcpStream, events: &Sender<Event>) {
    for line in BufReader::new(control).lines().map_while(Result::ok) {
        let _ = events.send(Event::Line(line));
    }
    let _ = events.send(Event::DiagtoolGone);
}

/// Pads the message name with dots up to the requested length in bytes.
pub fn filled_up(name: &str, length: usize) -> Bytes {
    let mut payload = BytesMut::with_capacity(length);
    payload.extend_from_slice(name.as_bytes());
    payload.resize(length, b'.');
    payload.freeze()
}

/// Turns an error of the standard library into text.
fn text(error: std::io::Error) -> String {
    error.to_string()
}
