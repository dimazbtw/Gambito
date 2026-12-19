# Makes the board textures of the themes Gelo, Lava, Oceano and Galáxia in assets/boards, from noise like make-boards.py:
# nothing photographed, nothing downloaded. Run from the repository root: python scripts/make-theme-boards.py
import numpy as np
from scipy.ndimage import zoom, gaussian_filter
from PIL import Image
N = 1280; C = N // 8
def noise(rng, shape, fy, fx):
    g = rng.standard_normal((int(shape[0] * fy) + 4, int(shape[1] * fx) + 4))
    z = zoom(g, (shape[0] / (g.shape[0] - 3), shape[1] / (g.shape[1] - 3)), order=3)[:shape[0], :shape[1]]
    return z / z.std()
def fbm(rng, shape, f, oct=5):
    s = 0; a = 1
    for o in range(oct): s = s + a * noise(rng, shape, min(f * 2 ** o, .5), min(f * 2 ** o, .5)); a *= .5
    return s / s.std()
def mix(a, b, t): return a + (b - a) * np.clip(t, 0, 1)[..., None]
def col(h): return np.array([int(h[i:i + 2], 16) for i in (1, 3, 5)], float)
def veins(rng, f=.006, warp=1.0):
    """Marble-like veins (0..1), used for ice cracks."""
    w1 = fbm(rng, (N, N), f) * warp; w2 = fbm(rng, (N, N), f * 1.3) * warp
    y, x = np.mgrid[0:N, 0:N] / N; m = 0
    for k, (fr, wd, a) in enumerate([(3.1, .030, .9), (6.3, .016, .55), (12., .010, .30)]):
        v = np.abs(np.sin(np.pi * (fr * (x * .8 + y * (.6 + .2 * k)) + .33 * w1 + .22 * w2 * (k + 1) ** .5)))
        m = m + np.exp(-v / wd * .55) * np.clip(.55 + .5 * noise(rng, (N, N), .006, .006), 0, 1) * a
    return np.clip(gaussian_filter(m, .7), 0, 1)
def cells(rng, g, warp=8.0):
    """Distance to the nearest Voronoi edge (px), on a jittered grid with a noise warp: cracks, caustics.
    The grid has a spare ring of cells, so the warp never runs off it (clipping there doubled points: solid blobs)."""
    n = N; gy = n // g + 5; jit = rng.uniform(.15, .85, (gy, gy, 2))
    y, x = np.mgrid[0:n, 0:n].astype(np.float32)
    y = np.clip(y + warp * fbm(rng, (n, n), .01, 3), -g, n + g - 1); x = np.clip(x + warp * fbm(rng, (n, n), .01, 3), -g, n + g - 1)
    cy, cx = (y // g).astype(int) + 2, (x // g).astype(int) + 2
    d = []
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            ny, nx = cy + dy, cx + dx
            d.append(np.hypot(y - (ny - 2 + jit[ny, nx, 0]) * g, x - (nx - 2 + jit[ny, nx, 1]) * g))
    d = np.sort(np.stack(d), axis=0)
    return d[1] - d[0]
def stars(rng, dens, big=.08):
    """Points of light: most tiny, a few with a halo."""
    s = np.zeros((N, N)); k = int(N * N * dens)
    ys, xs = rng.integers(0, N, k), rng.integers(0, N, k); s[ys, xs] = rng.pareto(2.5, k).clip(0, 6) * .5 + .3
    out = gaussian_filter(s, .6) * 3
    b = np.zeros((N, N)); kb = int(k * big); b[ys[:kb], xs[:kb]] = 1
    return np.clip(out + gaussian_filter(b, 2.2) * 25, 0, 1)
def assemble(light, dark, rng, var=.015, gap=.20):
    out = np.zeros((N, N, 3))
    for r in range(8):
        for c in range(8):
            out[r * C:(r + 1) * C, c * C:(c + 1) * C] = (light if (r + c) % 2 == 0 else dark)() * (1 + rng.uniform(-var, var))
    m = np.zeros((N, N))
    for k in range(1, 8): m[k * C - 1:k * C + 1, :] = 1; m[:, k * C - 1:k * C + 1] = 1
    out *= (1 - gap * gaussian_filter(m, .6))[..., None]
    return np.clip(out, 0, 255)
def cut(im, rng):
    def f():
        y, x = rng.integers(0, N - C, 2); return np.rot90(im[y:y + C, x:x + C], rng.integers(0, 4))
    return f
def save(name, im): Image.fromarray(im.astype(np.uint8)).save(f'assets/boards/{name}.webp', quality=86, method=6)

rng = np.random.default_rng(11)
# Gelo: frosted white and glacier blue, the cracks of a frozen lake, a little frost glitter
L = mix(col('#eef6fb'), col('#d5e7f2'), .5 + .25 * fbm(rng, (N, N), .004)); L = mix(L, col('#9fc6df'), veins(rng) * .55)
L = mix(L, col('#ffffff'), stars(rng, .0009, 0) * .9)
D = mix(col('#8fb6d4'), col('#6d9bc1'), .5 + .3 * fbm(rng, (N, N), .004)); D = mix(D, col('#e6f4fc'), veins(rng) * .75)
D = mix(D, col('#ffffff'), stars(rng, .0007, 0) * .8)
save('ice', assemble(cut(L, rng), cut(D, rng), rng))
# Lava: warm ash, and basalt split by glowing cracks
L = mix(col('#d9c8b2'), col('#c2ad96'), .5 + .3 * fbm(rng, (N, N), .006)); L = mix(L, col('#8f7a66'), np.clip(noise(rng, (N, N), .5, .5) - 1.6, 0, 1) * .5)
e = cells(rng, 58, 10); core = np.exp(-(e / 1.3) ** 2); glow = gaussian_filter(core, 5)
D = mix(col('#77513f'), col('#5f3f33'), .5 + .35 * fbm(rng, (N, N), .006))
D = mix(D, col('#3d2620'), np.clip(gaussian_filter(core, 2.5) * 2.2, 0, 1) * .55)   # cooled, darker rims along the cracks
D = mix(D, col('#ff6a1a'), np.clip(glow * 3.2, 0, 1) * .8); D = mix(D, col('#ffd27a'), core * .95)
save('lava', assemble(cut(L, rng), cut(D, rng), rng))
# Oceano: wet sand with ripples, and teal water with caustics
y = np.mgrid[0:N, 0:N][0]
L = mix(col('#efdfbb'), col('#e2cc9e'), .5 + .25 * fbm(rng, (N, N), .005) + .12 * np.sin((y + 22 * fbm(rng, (N, N), .004)) * 2 * np.pi / 34))
L = L * (1 + .035 * gaussian_filter(rng.standard_normal((N, N)), .6))[..., None]
e = cells(rng, 46, 14); ca = np.exp(-(e / 1.8) ** 2)
e2 = cells(rng, 23, 7); ca2 = np.exp(-(e2 / 1.2) ** 2)
lit = np.clip(.55 + .45 * fbm(rng, (N, N), .004), .15, 1)                  # caustics come and go across the water
ca = np.clip((ca * .55 + gaussian_filter(ca, 3) * .45 + ca2 * .28) * lit, 0, 1)
D = mix(col('#3f909c'), col('#2c7684'), .5 + .3 * fbm(rng, (N, N), .004)); D = mix(D, col('#b8f2f4'), ca * .85)
save('ocean', assemble(cut(L, rng), cut(D, rng), rng))
# Galáxia: pale lilac haze, and a blue-violet sky with nebulae and stars
L = mix(col('#e2def5'), col('#d2d5f1'), .5 + .3 * fbm(rng, (N, N), .004)); L = mix(L, col('#efd8ef'), np.clip(fbm(rng, (N, N), .003), 0, 1) * .5)
D = mix(col('#6264b2'), col('#4f73b8'), .5 + .35 * fbm(rng, (N, N), .003)); D = mix(D, col('#8a5bb4'), np.clip(fbm(rng, (N, N), .0035), 0, 1) * .55)
D = mix(D, col('#ffffff'), stars(rng, .0016) * .95)
save('galaxy', assemble(cut(L, rng), cut(D, rng), rng))
print('ok')
