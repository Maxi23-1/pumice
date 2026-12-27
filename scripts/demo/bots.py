"""Made-up friends for the demo server: just enough of the 1.21.1 protocol to join, say something and stay.

Only for a server of this computer in offline mode.
"""
import io, socket, struct, threading, time, uuid, zlib

PROTOCOL = 767


def varint(n):
    out = bytearray()
    n &= 0xFFFFFFFF
    while True:
        out.append(n & 0x7F | (0x80 if n > 0x7F else 0))
        n >>= 7
        if not n:
            return bytes(out)


def string(s):
    return varint(len(s.encode())) + s.encode()


def read_varint(f):
    n = shift = 0
    while True:
        b = f.read(1)
        if not b:
            raise ConnectionError("closed")
        n |= (b[0] & 0x7F) << shift
        shift += 7
        if not b[0] & 0x80:
            return n


class Friend(threading.Thread):
    def __init__(self, name, port, line=None, delay=0):
        super().__init__(daemon=True)
        self.name_, self.port, self.line, self.delay = name, port, line, delay
        self.threshold, self.joined, self.closing = -1, threading.Event(), False
        self.lock = threading.Lock()

    def send(self, packet, data=b""):
        body = varint(packet) + data
        if self.threshold >= 0:
            body = varint(len(body)) + zlib.compress(body) if len(body) >= self.threshold else varint(0) + body
        with self.lock:
            self.sock.sendall(varint(len(body)) + body)

    def receive(self):
        body = self.file.read(read_varint(self.file))
        if self.threshold >= 0:
            f = io.BytesIO(body)
            size = read_varint(f)
            body = zlib.decompress(f.read()) if size else f.read()
        f = io.BytesIO(body)
        return read_varint(f), f

    def leave(self):
        self.closing = True
        try:
            self.sock.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass

    def say(self):
        time.sleep(self.delay)
        self.send(0x06, string(self.line) + struct.pack(">qqB", int(time.time() * 1000), 0, 0) + varint(0) + bytes(3))

    def run(self):
        try:
            self.sock = socket.create_connection(("127.0.0.1", self.port), timeout=60)
            self.file = self.sock.makefile("rb")
            self.send(0x00, varint(PROTOCOL) + string("localhost") + struct.pack(">H", self.port) + varint(2))
            self.send(0x00, string(self.name_) + uuid.uuid3(uuid.NAMESPACE_DNS, self.name_).bytes)
            state = "login"
            while True:
                packet, f = self.receive()
                if state == "login":
                    if packet == 0x03:
                        self.threshold = read_varint(f)
                    elif packet == 0x02:
                        self.send(0x03)
                        state = "config"
                        self.send(0x00, string("en_us") + struct.pack(">b", 4) + varint(0) + b"\x01\x7f" + varint(1) + b"\x00\x01")
                    elif packet == 0x00:
                        raise ConnectionError(f.read().decode(errors="replace"))
                elif state == "config":
                    if packet == 0x0E:  # known packs
                        self.send(0x07, varint(0))
                    elif packet == 0x04:
                        self.send(0x04, f.read())
                    elif packet == 0x03:
                        self.send(0x03)
                        state = "play"
                elif packet == 0x26:  # keep alive
                    self.send(0x18, f.read())
                elif packet == 0x40:  # where the player is
                    f.read(8 * 3 + 4 * 2 + 1)
                    self.send(0x00, varint(read_varint(f)))
                    if not self.joined.is_set():
                        self.joined.set()
                        if self.line:
                            threading.Thread(target=self.say, daemon=True).start()
                elif packet == 0x0C:  # a batch of chunks arrived
                    self.send(0x08, struct.pack(">f", 5.0))
        except (OSError, ConnectionError) as e:
            if not self.closing:
                print(f"{self.name_} left: {e}"[:300], flush=True)
