# Makes crates/simplesim-app/test_data/dynamic_64x48.png: a 64 x 48 RGB PNG whose deflate
# data uses dynamic-Huffman blocks (made by Python's zlib), for the png_picture tests.
# Run: python3 -I scripts/make_dynamic_png_fixture.py   (the pixel formula is repeated in
# png_picture.rs: r = 4x mod 256, g = 5y mod 256, b = 7xy mod 251).
import struct, zlib
W, H = 64, 48
raw = bytearray()
for y in range(H):
    raw.append(0)  # filter: none
    for x in range(W):
        raw += bytes(((4 * x) % 256, (5 * y) % 256, (7 * x * y) % 251))
z = zlib.compress(bytes(raw), 9)
assert (z[2] >> 1) & 3 == 2, "first block is not dynamic Huffman"
def chunk(k, d):
    return struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 2, 0, 0, 0)) + chunk(b"IDAT", z) + chunk(b"IEND", b"")
open("crates/simplesim-app/test_data/dynamic_64x48.png", "wb").write(png)
print(len(png), "bytes")
