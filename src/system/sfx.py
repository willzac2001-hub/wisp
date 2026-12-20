"""Makes Wisp's system sounds: start-up, shutting down, a message, charger in and out, an error. Usage: sfx.py <folder>
Soft, rounded tones: pure sine notes with a quiet octave on top (like a soft mallet), a slow fade in so nothing clicks,
a fade out to true silence, a little room echo, and kept well below full volume. Made at 48 kHz, the rate most sound
chips and screens run at, so nothing has to be converted on the way out (conversion is what made the old ones gritty)."""
import math, struct, sys, wave, os
R = 48000

def tone(f, start, length, vol=0.5, attack=0.03, decay=3.0):
    """One soft note: a sine, plus its octave at a fifth of the level that dies away faster (that gives it a soft 'mallet' start)."""
    out = []; n = int(length * R); a = max(1, int(attack * R)); rel = max(1, int(0.25 * n))
    for i in range(n):
        t = i / R
        env = (0.5 - 0.5 * math.cos(math.pi * min(1, i / a))) * math.exp(-decay * t)      # smooth rise, then a gentle fall
        if i > n - rel: env *= 0.5 + 0.5 * math.cos(math.pi * (i - (n - rel)) / rel)       # fade out completely: no click at the end
        v = math.sin(2 * math.pi * f * t) + 0.2 * math.exp(-decay * 2 * t) * math.sin(2 * math.pi * 2 * f * t)
        out.append((start + t, vol * env * v))
    return out

def write(name, parts, total, level=0.35):
    buf = [0.0] * int(total * R)
    for p in parts:
        for t, v in p:
            k = int(t * R)
            if k < len(buf): buf[k] += v
    # a small room: a few soft, darker echoes, so the notes don't sound bare
    for delay, gain in ((0.043, 0.22), (0.071, 0.16), (0.113, 0.11), (0.167, 0.07)):
        d = int(delay * R); prev = 0.0
        echo = [0.0] * len(buf)
        for k in range(d, len(buf)): prev = prev + 0.35 * (buf[k - d] - prev); echo[k] = gain * prev   # low-passed copy
        buf = [x + y for x, y in zip(buf, echo)]
    fade = int(0.08 * R)                                                  # the last moment always ends in silence
    for k in range(max(0, len(buf) - fade), len(buf)): buf[k] *= (len(buf) - k) / fade
    peak = max(1e-9, max(abs(x) for x in buf)); out = os.path.join(sys.argv[1], name + '.wav')
    with wave.open(out, 'wb') as w:
        w.setparams((1, 2, R, 0, 'NONE', '')); w.writeframes(b''.join(struct.pack('<h', int(32767 * level * x / peak)) for x in buf))

n = lambda s: 440 * 2 ** ((s - 69) / 12)   # MIDI note number to Hz
os.makedirs(sys.argv[1], exist_ok=True)
# start-up: a warm chord that blooms, notes arriving one after another, low and unhurried
write('start', [tone(n(48), 0.00, 2.2, 0.35, attack=0.08, decay=1.4), tone(n(55), 0.10, 2.0, 0.40, attack=0.06, decay=1.6),
                tone(n(60), 0.22, 1.9, 0.42, attack=0.05, decay=1.8), tone(n(64), 0.36, 1.8, 0.36, attack=0.05, decay=2.0),
                tone(n(67), 0.50, 1.7, 0.30, attack=0.05, decay=2.2)], 2.6, 0.38)
write('off', [tone(n(67), 0.00, 1.1, 0.40, decay=3.2), tone(n(64), 0.16, 1.1, 0.40, decay=3.2), tone(n(60), 0.32, 1.3, 0.42, decay=2.8)], 1.7, 0.32)
# small sounds: lower than before (high notes pierce through laptop speakers) and quieter
write('note', [tone(n(72), 0.0, 0.45, 0.45, attack=0.015, decay=7), tone(n(79), 0.08, 0.5, 0.40, attack=0.015, decay=6.5)], 0.75, 0.26)
write('plug', [tone(n(67), 0.0, 0.4, 0.45, attack=0.015, decay=7), tone(n(72), 0.09, 0.5, 0.45, attack=0.015, decay=6)], 0.75, 0.26)
write('unplug', [tone(n(72), 0.0, 0.4, 0.45, attack=0.015, decay=7), tone(n(67), 0.09, 0.5, 0.45, attack=0.015, decay=6)], 0.75, 0.26)
write('error', [tone(n(57), 0.0, 0.45, 0.45, attack=0.02, decay=6), tone(n(53), 0.14, 0.55, 0.45, attack=0.02, decay=5)], 0.85, 0.28)
