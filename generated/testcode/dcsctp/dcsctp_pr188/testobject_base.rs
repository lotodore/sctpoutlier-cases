// SPDX-License-Identifier: MIT OR Apache-2.0

//! An SCTP server based on dcsctp. It only talks to 127.0.0.1 and reports to the
//! diagtool what the application sees. The tests share this code, but every one
//! only contains the parts it needs.
//!
//! dcsctp does not open any network sockets, has no threads and no clock.
//! `process_event` hands it the packets of the diagtool and the current time, and
//! `handle_socket_events` sends the packets that dcsctp has created.

use bytes::Bytes;
use dcsctp::api::{DcSctpSocket, Message, Options, SocketEvent, SocketTime};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Instant;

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
        thread::spawn(move || wait_for_end(receiving_socket, &sender));

        let mut testobject = Testobject {
            socket: dcsctp::new_socket("testobject", options),
            udp,
            control,
            events,
            started: Instant::now(),
            messages: VecDeque::new(),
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
    ///
    /// The dots at the end of a text only fill up the message to the size the test needs.
    /// The report contains the whole length instead.
    fn report_received_messages(&mut self) {
        while let Some(message) = self.messages.pop_front() {
            let text = String::from_utf8_lossy(&message.payload);
            let (text, length) = (text.trim_end_matches('.'), message.payload.len());
            let sid = message.stream_id;
            self.report(&format!("received \"{text}\" length={length} sid={sid}"));
        }
    }

    /// Sends one line to the diagtool. It appears in the log of the diagtool.
    ///
    /// An error is ignored: the diagtool has ended then, which is normal after the
    /// last step of a test. `wait_for_end` notices it as well.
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

    /// Waits for the next packet, or until a timer of dcsctp expires.
    fn process_event(&mut self) {
        let next_timer = self.socket.poll_timeout() - self.now();
        let event = self.events.recv_timeout(next_timer);
        // Also handles the timers that have expired.
        self.socket.advance_time(self.now());
        match event {
            Ok(Event::Packet(packet)) => self.socket.handle_input(packet),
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

/// Thread that waits until the diagtool closes the connection. It does not send
/// anything in this test.
fn wait_for_end(mut control: TcpStream, events: &Sender<Event>) {
    let _ = control.read(&mut [0]);
    let _ = events.send(Event::DiagtoolGone);
}

/// Turns an error of the standard library into text.
fn text(error: std::io::Error) -> String {
    error.to_string()
}
