# Génère app/src-tauri/icons/icon.ico (16 à 256 px) : même dessin que src-tauri/src/icon.rs, couleur « à l'écoute »
import math, os, struct, zlib

def SegDist(Px, Py, Ax, Ay, Bx, By):
    Dx, Dy = Bx - Ax, By - Ay
    T = max(0.0, min(1.0, ((Px - Ax) * Dx + (Py - Ay) * Dy) / max(Dx * Dx + Dy * Dy, 1e-6)))
    return math.hypot(Px - Ax - T * Dx, Py - Ay - T * Dy)

def Draw(Size, Rgb):
    S = float(Size)
    Cov = lambda D: max(0.0, min(1.0, 0.5 - D * S))
    Rows = []
    for Y in range(Size):
        Row = bytearray([0])  # filtre PNG « none »
        for X in range(Size):
            Px, Py = (X + 0.5) / S, (Y + 0.5) / S
            Disc = Cov(math.hypot(Px - 0.5, Py - 0.5) - 0.48)
            Head = Cov(SegDist(Px, Py, 0.5, 0.30, 0.5, 0.46) - 0.10)
            R = math.hypot(Px - 0.5, Py - 0.47)
            Arc = Cov(abs(R - 0.19) - 0.035) if Py > 0.47 else 0.0
            Stem = Cov(SegDist(Px, Py, 0.5, 0.66, 0.5, 0.78) - 0.035)
            Foot = Cov(SegDist(Px, Py, 0.40, 0.79, 0.60, 0.79) - 0.035)
            G = max(Head, Arc, Stem, Foot)
            Row += bytes(int(C * (1 - G) + 255 * G) for C in Rgb) + bytes([int(Disc * 255)])
        Rows.append(bytes(Row))
    Raw = b''.join(Rows)
    Chunk = lambda T, D: struct.pack('>I', len(D)) + T + D + struct.pack('>I', zlib.crc32(T + D) & 0xffffffff)
    return b'\x89PNG\r\n\x1a\n' + Chunk(b'IHDR', struct.pack('>IIBBBBB', Size, Size, 8, 6, 0, 0, 0)) + Chunk(b'IDAT', zlib.compress(Raw, 9)) + Chunk(b'IEND', b'')

Sizes = [16, 24, 32, 48, 64, 128, 256]
Pngs = [Draw(S, (0x00, 0x67, 0xc0)) for S in Sizes]
Head = struct.pack('<HHH', 0, 1, len(Sizes))
Off = 6 + 16 * len(Sizes)
Dir = b''
for S, P in zip(Sizes, Pngs):
    Dir += struct.pack('<BBBBHHII', S % 256, S % 256, 0, 0, 1, 32, len(P), Off)
    Off += len(P)
Out = os.path.join(os.path.dirname(__file__), '..', 'app', 'src-tauri', 'icons')
os.makedirs(Out, exist_ok=True)
open(os.path.join(Out, 'icon.ico'), 'wb').write(Head + Dir + b''.join(Pngs))
open(os.path.join(Out, 'icon.png'), 'wb').write(Pngs[-1])
print('icône générée :', os.path.abspath(Out))
