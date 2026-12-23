#!/usr/bin/env python3
"""Builds Wisp's offline map of South Wales from Ordnance Survey open data (Open Government Licence):
OS VectorMap District (full colour raster, 2.5 m a pixel) with hill shading from OS Terrain 50, the heights
themselves, and place names from OS Open Names. Everything stays on the British National Grid, so grid references
need no conversion.

Writes  out/maps.bin   tiles in levels (250 px JPEG tiles, 2.5 m a pixel at level 0, halving each level),
                       followed by the height grid
        out/names.tsv  name, kind, easting, northing (populated places, hills, water, woods)
Usage: build-maps.py WORK_DIR OUT_DIR [E_MIN E_MAX N_MIN N_MAX]   (metres; default South Wales)
Format of maps.bin (little-endian):
  b"WISPMAP1", u32 levels, u32 tile_px, f64 e_min, f64 n_max,
  per level: u32 cols, u32 rows, f64 metres_per_px, then (cols*rows + 1) u64 offsets (tile i = bytes[off[i]:off[i+1]],
             empty when equal), row 0 at the top (north)
  then the tile bytes; then b"HGT1", u32 w, u32 h, f64 e0, f64 n_top, f64 cell, i16[w*h] metres (row 0 north),
  and at the very end u64: where b"HGT1" starts."""
import sys, os, io, re, json, zipfile, struct, urllib.request, csv, glob
import numpy as np
from PIL import Image

W, O = sys.argv[1], sys.argv[2]; os.makedirs(W, exist_ok=True); os.makedirs(O, exist_ok=True)
E0, E1, N0, N1 = (int(x) for x in sys.argv[3:7]) if len(sys.argv) >= 7 else (220000, 360000, 160000, 240000)
TILE, MPP0, SRC = 250, 2.5, 4000                     # one 10 km source image = 16 x 16 level-0 tiles
API = "https://api.os.uk/downloads/v1/products"
LET = "ABCDEFGHJKLMNOPQRSTUVWXYZ"

def sq(e, n):  # the two letters for the 100 km square holding (e, n)
    e1, n1 = int(e // 100000), int(n // 100000)
    l1 = (19 - n1) - (19 - n1) % 5 + (e1 + 10) // 5; l2 = (19 - n1) * 5 % 25 + e1 % 5
    return LET[l1] + LET[l2]

def get(product, area, fmt, sub=None):
    lst = json.load(urllib.request.urlopen(f"{API}/{product}/downloads"))
    x = [d for d in lst if d.get("area") == area and d.get("format") == fmt and (sub is None or d.get("subformat") == sub)][0]
    p = os.path.join(W, f"{product}_{area}_{(sub or fmt).replace(' ', '')}.zip")
    if not os.path.exists(p) or os.path.getsize(p) != x["size"]:
        print("downloading", product, area, x["size"] >> 20, "MB", flush=True); urllib.request.urlretrieve(x["url"], p)
    return zipfile.ZipFile(p)

# ---- heights: OS Terrain 50, 50 m grid, as one array over the area (row 0 = north) ----
HW, HH = (E1 - E0) // 50, (N1 - N0) // 50; hgt = np.zeros((HH, HW), np.float32)
tz = get("Terrain50", "GB", "ASCII Grid and GML (Grid)")
for name in tz.namelist():
    m = re.search(r"/([a-z]{2})(\d)(\d)_OST50GRID_\d+\.zip$", name, re.I)
    if not m: continue
    sqn = m.group(1).upper(); i1, i2 = LET.index(sqn[0]), LET.index(sqn[1])
    e100 = ((i1 - 2) % 5) * 5 + i2 % 5; n100 = 19 - (i1 // 5) * 5 - i2 // 5
    te, tn = e100 * 100000 + int(m.group(2)) * 10000, n100 * 100000 + int(m.group(3)) * 10000
    if te + 10000 <= E0 or te >= E1 or tn + 10000 <= N0 or tn >= N1: continue
    inner = zipfile.ZipFile(io.BytesIO(tz.read(name))); asc = [n for n in inner.namelist() if n.lower().endswith(".asc")][0]
    lines = inner.read(asc).decode().splitlines(); head = {}; k = 0
    while lines[k].split()[0].lower() in ("ncols", "nrows", "xllcorner", "yllcorner", "cellsize", "nodata_value"): head[lines[k].split()[0].lower()] = float(lines[k].split()[1]); k += 1
    a = np.array([[float(v) for v in l.split()] for l in lines[k:k + int(head["nrows"])]], np.float32)
    x0 = int((head["xllcorner"] - E0) // 50); y0 = int((N1 - (head["yllcorner"] + head["nrows"] * 50)) // 50)
    xs, ys = max(0, -x0), max(0, -y0); xe, ye = min(a.shape[1], HW - x0), min(a.shape[0], HH - y0)
    if xe > xs and ye > ys: hgt[y0 + ys:y0 + ye, x0 + xs:x0 + xe] = a[ys:ye, xs:xe]
print("heights", hgt.min(), hgt.max(), flush=True)

def shade_for(e, n, px, mpp):
    """Hill shading (0.82..1.0 multiplier) for a tile whose top-left is (e, n), px pixels at mpp metres."""
    xs = (e - E0) / 50 + (np.arange(px) + 0.5) * mpp / 50; ys = (N1 - n) / 50 + (np.arange(px) + 0.5) * mpp / 50
    def at(yy, xx):
        x0 = np.clip(np.floor(xx).astype(int), 0, HW - 2); y0 = np.clip(np.floor(yy).astype(int), 0, HH - 2); fx = np.clip(xx - x0, 0, 1); fy = np.clip(yy - y0, 0, 1)
        return (hgt[y0, x0] * (1 - fx) + hgt[y0, x0 + 1] * fx) * (1 - fy) + (hgt[y0 + 1, x0] * (1 - fx) + hgt[y0 + 1, x0 + 1] * fx) * fy
    X, Y = np.meshgrid(xs - 0.5, ys - 0.5); z = at(Y, X); d = max(mpp, 25.0) / 50
    dzdx = (at(Y, X + d) - at(Y, X - d)) / (2 * d * 50); dzdy = (at(Y + d, X) - at(Y - d, X)) / (2 * d * 50)
    # light from the north-west, 45 degrees up
    nx, ny, nz = -dzdx, dzdy, np.ones_like(z); ln = np.sqrt(nx * nx + ny * ny + 1); l = np.array([-1, 1, 1.41]) / np.linalg.norm([-1, 1, 1.41])
    s = (nx * l[0] + ny * l[1] + nz * l[2]) / ln; return np.clip(0.82 + 0.18 * (s / l[2]), 0.82, 1.06)

# ---- level 0 tiles from the 10 km images ----
cols0, rows0 = (E1 - E0) // 625, (N1 - N0) // 625; tmp = os.path.join(W, "l0"); os.makedirs(tmp, exist_ok=True)
zips = {}
for te in range(E0 - E0 % 10000, E1, 10000):
    for tn in range(N0 - N0 % 10000, N1, 10000):
        s = sq(te, tn); name = f"{s}{(te % 100000) // 10000}{(tn % 100000) // 10000}.tif"
        if s not in zips: zips[s] = get("VectorMapDistrict", s, "GeoTIFF", "Full Colour")
        hit = [n for n in zips[s].namelist() if n.endswith("/" + name)]
        if not hit: print("missing", name); continue
        im = Image.open(io.BytesIO(zips[s].read(hit[0]))).convert("RGB"); a = np.asarray(im, np.float32)
        for j in range(16):
            for i in range(16):
                e, n = te + i * 625, tn + 10000 - j * 625; c, r = (e - E0) // 625, (N1 - n) // 625
                if not (0 <= c < cols0 and 0 <= r < rows0): continue
                t = a[j * 250:(j + 1) * 250, i * 250:(i + 1) * 250] * shade_for(e, n, 250, MPP0)[..., None]
                Image.fromarray(np.clip(t, 0, 255).astype(np.uint8)).save(f"{tmp}/{c}_{r}.png")
        print("tile", name, flush=True)

# ---- pyramid: each level halves the one below; JPEG for the file ----
levels = []; cur = {(c, r): f"{tmp}/{c}_{r}.png" for c in range(cols0) for r in range(rows0) if os.path.exists(f"{tmp}/{c}_{r}.png")}
cols, rows, mpp, lv = cols0, rows0, MPP0, 0
while True:
    enc = {}
    for (c, r), p in cur.items():
        b = io.BytesIO(); Image.open(p).save(b, "JPEG", quality=72, optimize=True); enc[(c, r)] = b.getvalue()
    levels.append((cols, rows, mpp, enc)); print("level", lv, cols, rows, len(enc), sum(len(v) for v in enc.values()) >> 20, "MB", flush=True)
    if cols <= 2 and rows <= 2: break
    nc, nr = (cols + 1) // 2, (rows + 1) // 2; nxt = {}; d = os.path.join(W, f"l{lv + 1}"); os.makedirs(d, exist_ok=True)
    for c in range(nc):
        for r in range(nr):
            parts = [(c * 2 + dx, r * 2 + dy) for dx in (0, 1) for dy in (0, 1) if (c * 2 + dx, r * 2 + dy) in cur]
            if not parts: continue
            canvas = Image.new("RGB", (500, 500), (255, 255, 255))
            for (x, y) in parts: canvas.paste(Image.open(cur[(x, y)]), ((x - c * 2) * 250, (y - r * 2) * 250))
            p = f"{d}/{c}_{r}.png"; canvas.resize((250, 250), Image.LANCZOS).save(p); nxt[(c, r)] = p
    cur, cols, rows, mpp, lv = nxt, nc, nr, mpp * 2, lv + 1

# ---- write maps.bin ----
with open(os.path.join(O, "maps.bin"), "wb") as f:
    f.write(b"WISPMAP1" + struct.pack("<IIdd", len(levels), TILE, E0, N1))
    head_len = 8 + 4 + 4 + 16 + sum(4 + 4 + 8 + 8 * (c * r + 1) for c, r, _, _ in levels); pos = head_len; blobs = []
    for c, r, m, enc in levels:
        f.write(struct.pack("<IId", c, r, m)); offs = []
        for rr in range(r):
            for cc in range(c):
                offs.append(pos); b = enc.get((cc, rr), b""); blobs.append(b); pos += len(b)
        offs.append(pos); f.write(struct.pack(f"<{len(offs)}Q", *offs))
    assert f.tell() == head_len
    for b in blobs: f.write(b)
    hs = f.tell(); f.write(b"HGT1" + struct.pack("<IIddd", HW, HH, E0, N1, 50.0)); f.write(np.round(hgt).astype("<i2").tobytes()); f.write(struct.pack("<Q", hs))

# ---- place names ----
nz = get("OpenNames", "GB", "CSV"); hdr = [h for h in nz.namelist() if re.search(r"header", h, re.I) and h.lower().endswith(".csv")]
cols_ = next(csv.reader(io.StringIO(nz.read(hdr[0]).decode("utf-8-sig")))) if hdr else None
ix = {k: (cols_.index(k) if cols_ and k in cols_ else d) for k, d in [("NAME1", 2), ("NAME2", 4), ("TYPE", 6), ("LOCAL_TYPE", 7), ("GEOMETRY_X", 8), ("GEOMETRY_Y", 9)]}
keep = {"populatedPlace", "landform", "hydrography", "landcover"}; out = []
for n in nz.namelist():
    u = n.upper(); m = re.search(r"(^|/)DATA/([A-Z]{2})(\d)(\d)\.CSV$", u)
    if not m or n in hdr: continue
    for row in csv.reader(io.StringIO(nz.read(n).decode("utf-8-sig", "replace"))):
        try: e, nn = float(row[ix["GEOMETRY_X"]]), float(row[ix["GEOMETRY_Y"]])
        except (ValueError, IndexError): continue
        if not (E0 <= e < E1 and N0 <= nn < N1) or row[ix["TYPE"]] not in keep: continue
        for nm in (row[ix["NAME1"]], row[ix["NAME2"]]):
            if nm: out.append(f"{nm}\t{row[ix['LOCAL_TYPE']]}\t{int(e)}\t{int(nn)}")
with open(os.path.join(O, "names.tsv"), "w") as f: f.write("\n".join(sorted(set(out))) + "\n")
print("names", len(out))
