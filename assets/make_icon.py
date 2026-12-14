"""Generates GlassDock's supersampled Liquid Glass icon (icon.png, tray.png, icon.ico)."""
import os
import sys
import numpy as np
from PIL import Image

out = sys.argv[1] if len(sys.argv) > 1 else "assets"
os.makedirs(out, exist_ok=True)

S = 1024
k = S / 256.0
y, x = (np.mgrid[0:S, 0:S] + 0.5) / k  # 256x256 design coordinates


def lerp_stops(t, stops):
    t = np.clip(t, 0.0, 1.0)
    ts = [s[0] for s in stops]
    return np.stack([np.interp(t, ts, [s[1][i] for s in stops]) for i in range(len(stops[0][1]))], -1)


def over(dst, rgb, a):
    a = np.clip(a, 0.0, 1.0)[..., None]
    dst[..., :3] = rgb * a + dst[..., :3] * (1.0 - a)
    dst[..., 3:] = a + dst[..., 3:] * (1.0 - a)


def coverage(d):
    return np.clip(0.5 - d * k, 0.0, 1.0)


def hexc(h):
    return np.array([int(h[i:i + 2], 16) / 255.0 for i in (1, 3, 5)])


def sd_round_box(px, py, cx, cy, hw, hh, r):
    qx = np.abs(px - cx) - (hw - r)
    qy = np.abs(py - cy) - (hh - r)
    return np.hypot(np.maximum(qx, 0.0), np.maximum(qy, 0.0)) + np.minimum(np.maximum(qx, qy), 0.0) - r


img = np.zeros((S, S, 4), dtype=np.float64)

# 1. Squircle background (8..248, radius 56) with deep midnight + aurora mesh glow
sq = sd_round_box(x, y, 128.0, 128.0, 120.0, 120.0, 56.0)
inside_sq = coverage(sq)

base = lerp_stops(((x - 8.0) + (y - 8.0)) / 480.0, [(0.0, hexc("#151B30")), (1.0, hexc("#080B14"))])
layer = base.copy()
for cx, cy, col, rad, op in [
    (0.22, 0.24, "#38BDF8", 0.68, 0.78),
    (0.82, 0.30, "#0A84FF", 0.72, 0.92),
    (0.52, 0.86, "#8B5CF6", 0.70, 0.85),
    (0.18, 0.82, "#2DD4BF", 0.55, 0.42),
]:
    d = np.hypot(x - (8.0 + cx * 240.0), y - (8.0 + cy * 240.0)) / (rad * 240.0)
    a = np.clip(1.0 - d, 0.0, 1.0) ** 1.45 * op
    layer = hexc(col) * a[..., None] + layer * (1.0 - a[..., None])

over(img, layer, inside_sq)

# Subtle outer squircle glass rim highlight
white = np.ones(3)
sq_rim_t = ((x - 8.0) + (y - 8.0)) / 480.0
sq_rim_op = lerp_stops(sq_rim_t, [(0.0, [0.42]), (0.5, [0.08]), (1.0, [0.22])])[..., 0]
over(img, white, sq_rim_op * coverage(np.abs(sq + 1.2) - 1.2) * inside_sq)

# 2. Floating translucent file card peeking out of the glass dock
card_d = sd_round_box(x, y, 128.0, 102.0, 52.0, 40.0, 16.0)
# Soft ambient shadow under the card
card_sh = np.exp(-np.maximum(card_d, 0.0) / 14.0) * 0.32 * (card_d > 0.0)
over(img, np.zeros(3), card_sh * inside_sq)

card_cov = coverage(card_d)
card_grad = lerp_stops((y - 62.0) / 80.0, [(0.0, [0.58]), (0.6, [0.28]), (1.0, [0.16])])[..., 0]
over(img, hexc("#E8F4FF"), card_grad * card_cov)

# Card rim specular
card_rim_t = ((x - 76.0) + (y - 62.0)) / 184.0
card_rim = lerp_stops(card_rim_t, [(0.0, [0.92]), (0.55, [0.24]), (1.0, [0.52])])[..., 0]
over(img, white, card_rim * coverage(np.abs(card_d + 1.1) - 1.1) * card_cov)

# Two minimal frosted document lines on the floating card
line1 = sd_round_box(x, y, 118.0, 88.0, 26.0, 3.2, 3.0)
line2 = sd_round_box(x, y, 110.0, 101.0, 18.0, 3.2, 3.0)
over(img, white, 0.58 * coverage(line1))
over(img, white, 0.42 * coverage(line2))

# 3. Front Liquid Glass Dock Tray (with smooth top center dock lip)
tray_d = sd_round_box(x, y, 128.0, 154.0, 74.0, 44.0, 22.0)
# Soft drop shadow below & behind the glass tray
tray_sh_d = sd_round_box(x, y - 5.0, 128.0, 154.0, 74.0, 44.0, 22.0)
tray_sh = np.exp(-np.maximum(tray_sh_d, 0.0) / 16.0) * 0.46
over(img, np.zeros(3), tray_sh * (tray_d > -1.0) * inside_sq)

tray_cov = coverage(tray_d)
# Radial + directional frosted liquid glass sheen
glass_sheen = lerp_stops(
    np.hypot(x - 94.0, y - 122.0) / 150.0,
    [(0.0, [0.62]), (0.48, [0.26]), (1.0, [0.14])],
)[..., 0]
# Subtle iridescent cyan-ice tint on bottom-right bevel
tray_col = lerp_stops((x - 54.0) / 148.0, [(0.0, hexc("#F0F9FF")), (1.0, hexc("#BAE6FD"))])
over(img, tray_col, glass_sheen * tray_cov)

# Directional Fresnel bright specular rim on the front glass tray
tray_rim_t = ((x - 54.0) + (y - 110.0)) / 236.0
tray_rim = lerp_stops(tray_rim_t, [(0.0, [0.98]), (0.48, [0.22]), (1.0, [0.72])])[..., 0]
over(img, white, tray_rim * coverage(np.abs(tray_d + 1.6) - 1.6) * tray_cov)

# Minimal glowing glass dock handle pill centered inside front tray
handle_d = sd_round_box(x, y, 128.0, 155.0, 22.0, 4.0, 4.0)
over(img, white, 0.78 * coverage(handle_d))

# Premultiplied -> straight RGBA 8-bit
a = img[..., 3:]
rgb = np.where(a > 0.0, img[..., :3] / np.maximum(a, 1e-6), 0.0)
full = Image.fromarray((np.clip(np.concatenate([rgb, a], -1), 0.0, 1.0) * 255.0 + 0.5).astype(np.uint8), "RGBA")

sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
imgs = {n: full.resize((n, n), Image.LANCZOS) for n in sizes}
imgs[256].save(os.path.join(out, "icon.png"))
imgs[32].save(os.path.join(out, "tray.png"))
imgs[256].save(
    os.path.join(out, "icon.ico"),
    sizes=[(n, n) for n in sizes],
    append_images=[imgs[n] for n in sizes if n != 256],
)
print("Generated icon.png, tray.png, icon.ico")
