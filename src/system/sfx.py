"""Makes Wisp's system sounds: start-up, shutting down, a message, charger in and out. Usage: sfx.py <folder>
Soft sine tones with a gentle fade, so none of them is harsh through laptop speakers."""
import math, struct, sys, wave, os
R = 44100
def tone(f, start, length, vol=0.5, attack=0.012, decay=4.0):
    return [(start + i / R, vol * math.sin(2 * math.pi * f * i / R) * min(1, i / (attack * R)) * math.exp(-decay * i / R) * (0.75 + 0.25 * math.sin(2 * math.pi * f * 2 * i / R + 1)))
            for i in range(int(length * R))]
def write(name, parts, total, vol=1.0):
    buf = [0.0] * int(total * R)
    for p in parts:
        for t, v in p:
            k = int(t * R)
            if k < len(buf): buf[k] += v
    peak = max(1e-9, max(abs(x) for x in buf)); out = os.path.join(sys.argv[1], name + '.wav')
    with wave.open(out, 'wb') as w:
        w.setparams((1, 2, R, 0, 'NONE', '')); w.writeframes(b''.join(struct.pack('<h', int(26000 * vol * x / peak)) for x in buf))
n = lambda s: 440 * 2 ** ((s - 69) / 12)   # MIDI note number to Hz
os.makedirs(sys.argv[1], exist_ok=True)
# start-up: a warm rising chord, the notes arriving one after another
write('start', [tone(n(60), 0.00, 1.6, 0.5, decay=2.2), tone(n(64), 0.12, 1.5, 0.45, decay=2.4), tone(n(67), 0.24, 1.4, 0.42, decay=2.6), tone(n(72), 0.38, 1.3, 0.38, decay=2.8), tone(n(48), 0.0, 1.7, 0.3, decay=1.8)], 1.8, 0.8)
write('off', [tone(n(67), 0.00, 0.9, 0.45, decay=4), tone(n(64), 0.14, 0.8, 0.42, decay=4.5), tone(n(60), 0.28, 0.9, 0.45, decay=4)], 1.2, 0.7)
write('note', [tone(n(76), 0.0, 0.25, 0.5, decay=14), tone(n(83), 0.09, 0.3, 0.45, decay=12)], 0.45, 0.55)
write('plug', [tone(n(69), 0.0, 0.2, 0.5, decay=14), tone(n(76), 0.1, 0.3, 0.5, decay=11)], 0.45, 0.55)
write('unplug', [tone(n(76), 0.0, 0.2, 0.5, decay=14), tone(n(69), 0.1, 0.3, 0.5, decay=11)], 0.45, 0.55)
write('error', [tone(n(55), 0.0, 0.3, 0.5, decay=9), tone(n(54), 0.12, 0.35, 0.45, decay=9)], 0.5, 0.5)
