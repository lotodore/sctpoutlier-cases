// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The functions of testobject_base.h.
//
// dcsctp does not open any network sockets, has no threads and no clock.
// process_event() hands it the packets of the diagtool and the expired timers.
// While dcsctp works on them, it calls the functions at the end of this file, for
// example SendPacketWithStatus() to send a packet.
#include "testobject_base.h"

#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <sys/socket.h>

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <climits>
#include <csignal>
#include <cstring>
#include <iostream>
#include <random>
#include <stdexcept>
#include <vector>

#include "net/dcsctp/public/dcsctp_socket_factory.h"

// Ports. All of them are used on local addresses only, nothing leaves this
// computer. The SCTP port is 5000, the default of dcsctp.
constexpr uint16_t CONTROL_PORT = 9898;     // TCP, connection to the diagtool
constexpr uint16_t DIAGTOOL_PORT = 9899;    // SCTP over UDP, the diagtool
constexpr uint16_t TESTOBJECT_PORT = 9900;  // SCTP over UDP, this program

// Buffer sizes in bytes.
constexpr size_t MAX_PACKET_SIZE = 65536;  // larger than any UDP packet (65507)
constexpr size_t MAX_CONTROL_SIZE = 100;   // read at once, the rest follows later

// Ends the test if something failed that always has to work. The test would be
// worthless otherwise. main() prints the error.
void check(bool ok, const std::string& what) {
  if (!ok) {
    throw std::runtime_error(what + " (last system error: " + strerror(errno) + ")");
  }
}

// The current time in milliseconds, from any starting point.
static int64_t now_ms() {
  const auto time = std::chrono::steady_clock::now().time_since_epoch();
  return std::chrono::duration_cast<std::chrono::milliseconds>(time).count();
}

// Returns the address of a port on this computer.
static sockaddr_in localhost(uint16_t port) {
  sockaddr_in addr = {};
  addr.sin_family = AF_INET;
  addr.sin_port = htons(port);
  addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
  return addr;
}

// A timer of dcsctp. It only notes when it expires, handle_expired_timers() does
// the rest.
class Timer : public dcsctp::Timeout {
 public:
  explicit Timer(RunningTimers& timers) : timers_(timers) {}

  void Start(dcsctp::DurationMs duration, dcsctp::TimeoutID number) override {
    entry_ = {now_ms() + *duration, number};
    timers_.insert(entry_);
  }

  void Stop() override { timers_.erase(entry_); }

 private:
  RunningTimers& timers_;
  RunningTimers::value_type entry_ = {};
};

// Connects to the diagtool, which has to be started first, and waits until it has
// established the association.
//
// The diagtool starts as soon as it receives the id. It compares the id with its
// own one, so that programs of different tests are not mixed up.
Testobject::Testobject(const std::string& id, const dcsctp::DcSctpOptions& options) {
  connect_to_diagtool();
  open_udp_socket();
  socket_ = dcsctp::DcSctpSocketFactory().Create("testobject", *this, nullptr, options);
  report("test " + id);
  while (!connected_) {
    wait();
  }
}

// Connects to the diagtool.
void Testobject::connect_to_diagtool() {
  const sockaddr_in addr = localhost(CONTROL_PORT);
  const int on = 1;

  control_socket_ = socket(AF_INET, SOCK_STREAM, 0);
  check(control_socket_ >= 0, "socket");
  check(connect(control_socket_, (const sockaddr*)&addr, sizeof addr) == 0,
        "connect, is the diagtool running?");
  // Send every line immediately, the diagtool is waiting for it.
  check(setsockopt(control_socket_, IPPROTO_TCP, TCP_NODELAY, &on, sizeof on) == 0, "TCP_NODELAY");
  // Otherwise, sending a line would end this program if the diagtool is gone.
  signal(SIGPIPE, SIG_IGN);
}

// Opens the UDP socket. It only accepts packets of the diagtool.
void Testobject::open_udp_socket() {
  const sockaddr_in own_addr = localhost(TESTOBJECT_PORT);
  const sockaddr_in diagtool_addr = localhost(DIAGTOOL_PORT);

  udp_socket_ = socket(AF_INET, SOCK_DGRAM, 0);
  check(udp_socket_ >= 0, "socket");
  check(bind(udp_socket_, (const sockaddr*)&own_addr, sizeof own_addr) == 0, "bind");
  check(connect(udp_socket_, (const sockaddr*)&diagtool_addr, sizeof diagtool_addr) == 0,
        "connect");
}

// Reports every message the application receives until the association ends.
void Testobject::report_messages() {
  while (!association_ended_ && !diagtool_gone_) {
    report_received_messages();
    process_event();
  }
  report_received_messages();
  report("association ended");
}

// Reports the messages that have arrived so far. dcsctp does not provide their
// sequence numbers (SSN).
void Testobject::report_received_messages() {
  while (!messages_.empty()) {
    const dcsctp::DcSctpMessage& message = messages_.front();
    const std::string text(message.payload().begin(), message.payload().end());
    report("received \"" + text + "\" sid=" + std::to_string(*message.stream_id()));
    messages_.pop_front();
  }
}

// Sends a text as one message. Returns false if that was not possible.
bool Testobject::send_message(uint16_t sid, const std::string& text) {
  return send_text(sid, text, dcsctp::SendOptions());
}

// Sends a text as one message with a limited lifetime. When this time has passed,
// dcsctp abandons the message instead of retransmitting it (partial reliability,
// RFC 3758). Returns false if sending was not possible.
bool Testobject::send_expiring_message(uint16_t sid, const std::string& text, int milliseconds) {
  dcsctp::SendOptions options;
  options.lifetime = dcsctp::DurationMs(milliseconds);
  return send_text(sid, text, options);
}

// Hands a text to dcsctp as one message.
bool Testobject::send_text(uint16_t sid, const std::string& text, dcsctp::SendOptions options) {
  const std::vector<uint8_t> payload(text.begin(), text.end());
  dcsctp::DcSctpMessage message(dcsctp::StreamID(sid), dcsctp::PPID(0), payload);
  return socket_->Send(std::move(message), options) == dcsctp::SendStatus::kSuccess;
}

// Sends one line to the diagtool. It appears in the log of the diagtool.
//
// An error is ignored: the diagtool has ended then, which is normal after the last
// step of a test. receive_from_diagtool() notices it as well.
void Testobject::report(const std::string& line) {
  const std::string text = line + "\n";
  send(control_socket_, text.data(), text.size(), 0);
}

// Waits until something happens. Fails if that is pointless, because the diagtool
// has already ended.
void Testobject::wait() {
  check(!diagtool_gone_, "the diagtool has ended the test");
  process_event();
}

// Waits for the next packet, or until a timer of dcsctp expires.
void Testobject::process_event() {
  int max_wait = INT_MAX;
  if (!timers_.empty()) {
    const int64_t next_timer = timers_.begin()->first - now_ms();
    max_wait = std::clamp<int64_t>(next_timer, 0, max_wait);
  }
  pollfd sockets[] = {{udp_socket_, POLLIN, 0}, {control_socket_, POLLIN, 0}};
  poll(sockets, 2, max_wait);
  handle_expired_timers();
  if (sockets[0].revents != 0) {
    receive_packet();
  }
  if (sockets[1].revents != 0) {
    receive_from_diagtool();
  }
}

// Tells dcsctp about the timers that have expired. It may start or stop others
// meanwhile, so this looks for the next one every time.
void Testobject::handle_expired_timers() {
  while (!timers_.empty() && timers_.begin()->first <= now_ms()) {
    const dcsctp::TimeoutID number = timers_.begin()->second;
    timers_.erase(timers_.begin());
    socket_->HandleTimeout(number);
  }
}

// Passes a packet of the diagtool to dcsctp. An error is ignored, it only means
// that the diagtool has exited.
void Testobject::receive_packet() {
  std::vector<uint8_t> packet(MAX_PACKET_SIZE);
  const ssize_t length = recv(udp_socket_, packet.data(), packet.size(), 0);
  if (length > 0) {
    socket_->ReceivePacket(std::span(packet.data(), length));
  }
}

// Notices that the diagtool has closed the connection. It does not send anything
// in this test.
void Testobject::receive_from_diagtool() {
  char text[MAX_CONTROL_SIZE];
  const ssize_t length = recv(control_socket_, text, sizeof text, 0);
  if (length <= 0) {
    diagtool_gone_ = true;
  }
}

// Called by dcsctp to send a packet. An error is ignored: the packet is lost then,
// and SCTP has to cope with lost packets anyway.
dcsctp::SendPacketStatus Testobject::SendPacketWithStatus(std::span<const uint8_t> packet) {
  send(udp_socket_, packet.data(), packet.size(), 0);
  return dcsctp::SendPacketStatus::kSuccess;
}

// Called by dcsctp once for every timer it needs.
std::unique_ptr<dcsctp::Timeout> Testobject::CreateTimeout(webrtc::TaskQueueBase::DelayPrecision) {
  return std::make_unique<Timer>(timers_);
}

// Called by dcsctp to get the current time.
webrtc::Timestamp Testobject::Now() {
  return webrtc::Timestamp::Millis(now_ms());
}

// Called by dcsctp to get a random number, which is less than high.
uint32_t Testobject::GetRandomInt(uint32_t low, uint32_t high) {
  std::random_device random;
  return std::uniform_int_distribution<uint32_t>(low, high - 1)(random);
}

// Called by dcsctp if something went wrong, but the association still exists.
void Testobject::OnError(dcsctp::ErrorKind kind, absl::string_view text) {
  std::cerr << "dcsctp: " << dcsctp::ToString(kind) << ", " << text << "\n";
}

// Called by dcsctp for every received message.
void Testobject::OnMessageReceived(dcsctp::DcSctpMessage message) {
  messages_.push_back(std::move(message));
}
