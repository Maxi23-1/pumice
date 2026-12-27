"""Just enough NBT and Anvil to make up worlds."""
import gzip, struct, zlib


class Byte(int): tag = 1
class Short(int): tag = 2
class Long(int): tag = 4
class Float(float): tag = 5
class LongArray(list): tag = 12
class IntArray(list): tag = 11


def _str(s):
    b = s.encode()
    return struct.pack(">H", len(b)) + b


def _tag(v):
    """(tag id, payload). Plain Python values: int is Int, float is Double, list is List, dict is Compound."""
    if isinstance(v, bool): return 1, struct.pack(">b", v)
    if isinstance(v, Byte): return 1, struct.pack(">b", v)
    if isinstance(v, Short): return 2, struct.pack(">h", v)
    if isinstance(v, Long): return 4, struct.pack(">q", v)
    if isinstance(v, int): return 3, struct.pack(">i", v)
    if isinstance(v, Float): return 5, struct.pack(">f", v)
    if isinstance(v, float): return 6, struct.pack(">d", v)
    if isinstance(v, str): return 8, _str(v)
    if isinstance(v, LongArray): return 12, struct.pack(f">i{len(v)}q", len(v), *v)
    if isinstance(v, IntArray): return 11, struct.pack(f">i{len(v)}i", len(v), *v)
    if isinstance(v, dict):
        out = bytearray()
        for k, x in v.items():
            t, payload = _tag(x)
            out += bytes([t]) + _str(k) + payload
        return 10, bytes(out) + b"\0"
    items = [_tag(x) for x in v]
    kind = items[0][0] if items else 0
    return 9, bytes([kind]) + struct.pack(">i", len(items)) + b"".join(p for _, p in items)


def raw(root):
    return b"\x0a\0\0" + _tag(root)[1]


def save(path, root):
    with open(path, "wb") as f:
        f.write(gzip.compress(raw(root)))


def region(path, chunks):
    """Write an Anvil region file from {(x, z): compound}."""
    locations, body, sector = bytearray(4096), bytearray(), 2
    for (x, z), tag in sorted(chunks.items()):
        data = zlib.compress(raw(tag))
        block = struct.pack(">IB", len(data) + 1, 2) + data
        block += bytes(-len(block) % 4096)
        at = 4 * ((x & 31) + (z & 31) * 32)
        locations[at:at + 4] = struct.pack(">I", (sector << 8) | (len(block) // 4096))
        sector += len(block) // 4096
        body += block
    with open(path, "wb") as f:
        f.write(bytes(locations) + bytes(4096) + bytes(body))
