"""Usage: python trace_logo.py <logo.png> <crates/pv-cad/src/logo.rs>

Traces the Younergy logo PNG into simplified even-odd rings (normalised: x 0..aspect, y 0..1, y down)."""
import sys
import numpy as np
from PIL import Image
import contourpy

src, out = sys.argv[1], sys.argv[2]
im = np.asarray(Image.open(src).convert('RGBA')).astype(float) / 255.0
r, g, b, a = im[..., 0], im[..., 1], im[..., 2], im[..., 3]
# Orange coverage: alpha, minus whiteness (the white SOLAR letters are holes).
white = np.clip((g - 0.42) / (1.0 - 0.42), 0, 1)  # orange g≈0.42, white g=1
z = a * (1 - white)
z = np.pad(z, 1)
h, w = z.shape
gen = contourpy.contour_generator(z=z, line_type='Separate')
lines = gen.lines(0.5)

def dp(pts, eps):
    if len(pts) < 3:
        return pts
    a, b = pts[0], pts[-1]
    ab = b - a
    n = np.hypot(*ab)
    if n == 0:
        d = np.hypot(*(pts - a).T)
    else:
        d = np.abs(ab[0] * (pts[:, 1] - a[1]) - ab[1] * (pts[:, 0] - a[0])) / n
    i = int(np.argmax(d))
    if d[i] > eps:
        return np.vstack([dp(pts[: i + 1], eps)[:-1], dp(pts[i:], eps)])
    return np.vstack([a, b])

H = h - 2
rings = []
for l in lines:
    if len(l) < 8:
        continue
    l = np.asarray(l)
    # Split the closed ring at its farthest point for Douglas-Peucker.
    far = int(np.argmax(np.hypot(*(l - l[0]).T)))
    s = np.vstack([dp(l[: far + 1], 0.6)[:-1], dp(l[far:], 0.6)])
    s = s[:-1] if np.allclose(s[0], s[-1]) else s
    if len(s) < 3:
        continue
    rings.append([((x - 1) / H, (y - 1) / H) for x, y in s])
aspect = (w - 2) / H
pts = sum(len(r) for r in rings)
with open(out, 'w', encoding='utf-8', newline='\n') as f:
    f.write('//! Younergy logo, traced from `YOUNERGY LOGO devis.png` by `tools/trace_logo.py` (contour\n')
    f.write('//! at half coverage, Douglas-Peucker 0.6 px). Rings to fill even-odd; x in 0..ASPECT, y in 0..1, y down.\n\n')
    f.write(f'/// Width / height of the source image.\n#[allow(dead_code)]\npub const ASPECT: f64 = {aspect:.5};\n\n')
    f.write('/// Logo colour.\npub const COLOR: &str = "#ED6C13";\n\n')
    f.write('/// Outline rings (letters, bar, holes).\n#[rustfmt::skip]\n#[allow(clippy::approx_constant)]\npub const RINGS: &[&[[f64; 2]]] = &[\n')
    for r in rings:
        f.write('    &[' + ', '.join(f'[{x:.4}, {y:.4}]' for x, y in r) + '],\n')
    f.write('];\n')
print(len(rings), 'rings', pts, 'points, aspect', round(aspect, 3))
