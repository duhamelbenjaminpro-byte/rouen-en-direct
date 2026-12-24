"""Apprend à placer un bus entre deux relevés GPS, d'après des relevés enregistrés par releves.py.

Usage : python3 tools/modele_positions.py DOSSIER [DOSSIER…]        écrit data/allure.json

Deux ingrédients :
- l'allure habituelle (secondes pour 20 m) de chaque case de rue de 40 m et de chaque cap, arrêts et feux compris ;
- de petits arbres de décision qui combinent cette allure, la vitesse récente du bus, l'horaire en direct et la
  distance aux prochains arrêts. L'erreur annoncée est mesurée sur des courses jamais vues, avec une allure apprise
  seulement sur des passages antérieurs."""
import bisect, glob, gzip, json, math, os, sys
from collections import defaultdict
import numpy as np
from sklearn.ensemble import HistGradientBoostingRegressor
from sklearn.model_selection import GroupKFold

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
d = json.load(open(ROOT + '/data/d.json'))
tt = json.load(open(ROOT + '/data/tt.json'))
KY = 111_320.0
KX = KY * 0.651_294
B, STEP = 40, 20
S = [(s[1], s[2]) for s in d['s']]
line = {s: k for k, r in d['r'].items() for s in r['s']}
rail = lambda s: d['r'][line[s]]['t'] <= 2
G = {}


def geo(s):
    if s not in G:
        la = lo = 0
        p = []
        for a, b in zip(d['sh'][s][::2], d['sh'][s][1::2]):
            la += a
            lo += b
            p.append((lo / 1e5 * KX, la / 1e5 * KY))
        c = [0.0]
        for a, b in zip(p, p[1:]):
            c.append(c[-1] + math.dist(a, b))
        G[s] = (p, c)
    return G[s]


def proj(s, la, lo, frm):
    p, c = geo(s)
    x, y, bo, best = lo * KX, la * KY, 1e9, None
    for k in range(len(p) - 1):
        if c[k + 1] < frm - 80:
            continue
        (ax, ay), (bx, by) = p[k], p[k + 1]
        dx, dy = bx - ax, by - ay
        l = dx * dx + dy * dy
        t = max(0, min(1, ((x - ax) * dx + (y - ay) * dy) / l)) if l else 0
        o = math.hypot(x - ax - t * dx, y - ay - t * dy)
        if o < bo - 1:
            bo, best = o, c[k] + t * (c[k + 1] - c[k])
    return best, bo


def at(s, x):
    p, c = geo(s)
    x = max(0, min(x, c[-1]))
    k = min(max(bisect.bisect_right(c, x) - 1, 0), len(p) - 2)
    t = (x - c[k]) / max(c[k + 1] - c[k], 1e-6)
    return p[k][0] + (p[k + 1][0] - p[k][0]) * t, p[k][1] + (p[k + 1][1] - p[k][1]) * t


CC = {}


def cell(s, k):
    if (s, k) not in CC:
        x = k * STEP + STEP / 2
        a, b, m = at(s, x - 8), at(s, x + 8), at(s, x)
        h = int(((math.degrees(math.atan2(b[0] - a[0], b[1] - a[1])) + 360 + 22.5) % 360) // 45)
        CC[(s, k)] = (int(m[0] // B), int(m[1] // B), h)
    return CC[(s, k)]


SP = {}


def along(s, seq):
    k = (s, tuple(seq))
    if k not in SP:
        f, o = 0, []
        for i in seq:
            x, off = (None, 1e9) if i is None else proj(s, *S[i], f)
            if x is None or off > 200:
                o.append(None)
            else:
                o.append(x)
                f = x
        SP[k] = o
    return SP[k]


seqs = defaultdict(set)
for p in tt['p']:
    seqs[p[3]].add(tuple(tt['sq'][p[1]]))
ST = {}


def stops(s):
    if s not in ST:
        ST[s] = [x for x in along(s, max(sorted(seqs[s]), key=len)) if x is not None] if seqs[s] else []
    return ST[s]


# ---------- relevés ----------
T, TU = [], []
for D in sys.argv[1:]:
    fx, tr = {}, defaultdict(list)
    for l in open(D + '/pos.jsonl'):
        try:
            _, r, v, ts, la, lo, t = json.loads(l)
        except ValueError:
            continue
        t = t.split(':')[-1]
        if t in d['t'] and ts and ((v, t, ts) not in fx or r < fx[(v, t, ts)][0]):
            fx[(v, t, ts)] = (r, la, lo)
    for (v, t, ts), q in fx.items():
        tr[(v, t)].append((ts, *q))
    for (v, t), l in tr.items():
        s, out, frm = d['t'][t][0], [], 0
        for ts, r, la, lo in sorted(l):
            x, o = proj(s, la, lo, frm)
            if x is None or o > 60 or out and (x < out[-1][1] - 20 or ts - out[-1][0] < 3):
                continue
            out.append((ts, max(x, out[-1][1] if out else x)))
            frm = x - 150
        if len(out) >= 3 and out[-1][1] - out[0][1] > 100:
            T.append((t, s, out))
    want = {t for t, _, _ in T}
    for f in sorted(glob.glob(D + '/tu_*.gz')):
        try:
            j = json.load(gzip.open(f))
        except Exception:
            continue
        m = {}
        for e in j.get('entity', []):
            u = e.get('tripUpdate')
            k = u and u['trip']['tripId'].split(':')[-1]
            if k in want:
                g = lambda q, a, b: int((q.get(a) or q.get(b) or {}).get('time', 0))
                m[k] = [(d['sid'].get((q.get('stopId') or ':').split(':', 1)[-1]), g(q, 'arrival', 'departure'), g(q, 'departure', 'arrival')) for q in u.get('stopTimeUpdate', [])]
        TU.append((int(f.split('_')[-1][:-3]), m))
TU.sort(key=lambda x: x[0])
tts = [a for a, _ in TU]


def curve(t, s, seen, ts, x0):
    """Horaire en direct connu à l'instant `seen`, recalé sur le relevé (ts, x0) : avancée à l'instant demandé."""
    st = TU[max(0, bisect.bisect_right(tts, seen) - 1)][1].get(t) if TU else None
    if not st:
        return None, 999
    c, m = [], -1
    for (_, a, dp), x in zip(st, along(s, [q[0] for q in st])):
        if x is None or x < m or not a or c and a < c[-1][0]:
            continue
        m = x
        c += [(a, x), (max(a, dp), x)]
    if len(c) < 2:
        return None, 999
    v0 = next(((y - x) / (b - a) for (a, x), (b, y) in zip(c, c[1:]) if y > x and b > a), 7)
    v0 = min(18, max(2.5, v0))
    if x0 <= c[0][1]:
        tau = c[0][0] - (c[0][1] - x0) / v0
    else:
        tau = c[-1][0]
        for (a, x), (b, y) in zip(c, c[1:]):
            if x0 <= y + 0.5:
                tau = min(max(ts, a), b) if y - x < 1 else a + (b - a) * (x0 - x) / (y - x)
                break
    lag = ts - tau
    if abs(lag) > 180:
        return None, lag

    def f(q):
        q -= lag
        if q <= c[0][0]:
            return c[0][1] - v0 * (c[0][0] - q)
        for (a, x), (b, y) in zip(c, c[1:]):
            if q <= b:
                return x + (y - x) * ((q - a) / (b - a) if b > a else 1)
        return c[-1][1]
    return f, lag


# ---------- allure par case : une valeur par course ----------
F = defaultdict(dict)
for n, (t, s, f) in enumerate(T):
    xs = np.maximum.accumulate(np.array([a[1] for a in f], float) + np.arange(len(f)) * 1e-6)
    ts = np.array([a[0] for a in f], float)
    k0, k1 = int(xs[0] // STEP) + 1, int(xs[-1] // STEP)
    if k1 > k0:
        e = np.interp(np.arange(k0, k1 + 1) * float(STEP), xs, ts)
        for k in range(k0, k1):
            F[cell(s, k)].setdefault(n, []).append((min(e[k - k0 + 1] - e[k - k0], 90), e[k - k0]))
FS = {q: np.array([(n, np.mean([a for a, _ in l]), l[0][1]) for n, l in v.items()]) for q, v in F.items()}


def forecast(s, x, hs, v2, get):
    """Avancée après chaque délai de hs (croissants) en suivant l'allure habituelle ; part de cases connues."""
    x0, L, fb, out, kn, tot, el = x, geo(s)[1][-1], min(8.0, STEP / max(2.5, min(12, v2))), [], 0, 0, 0.0
    for h in hs:
        while el < h and x < L - 1:
            k = int(x // STEP)
            p = get(cell(s, k))
            tot += 1
            if p:
                kn += 1
                w = p[1] / (p[1] + 1.0)
                q = p[0] * w + fb * (1 - w)
            else:
                q = fb
            dx = (k + 1) * STEP - x
            t = q * dx / STEP
            if el + t >= h:
                x += dx * (h - el) / t
                el = h
            else:
                x += dx + 1e-6
                el += t
        out.append((x - x0, kn / max(tot, 1)))
    return out


def rows(past):
    X, y, g, H1, V = [], [], [], [], []
    for n, (t, s, f) in enumerate(T):
        st, L = stops(s), geo(s)[1][-1]
        for i in range(0, len(f) - 1):
            ts, x = f[i]
            nxt = [(b - ts, z - x) for b, z in f[i + 1:i + 5] if 8 <= b - ts <= 100]
            if not nxt:
                continue
            c, lag = curve(t, s, ts + 18, ts, x)
            lag = lag if lag == 999 else max(-600, min(600, lag))

            def get(q):
                a = FS.get(q)
                if a is None:
                    return None
                m = a[:, 0] != n
                if past:
                    m &= a[:, 2] < ts - 30
                return (a[m, 1].mean(), m.sum()) if m.any() else None
            k = bisect.bisect_right(st, x + 12)
            near = min((abs(x - q) for q in st), default=300)
            # chaque cas compte deux fois : véhicule déjà suivi, et véhicule vu pour la première fois (vitesse inconnue)
            for vu in (True, False):
                if vu and not (i and 8 <= ts - f[i - 1][0] <= 120):
                    continue
                v = v2 = still = -1
                if vu:
                    v = (x - f[i - 1][1]) / (ts - f[i - 1][0])
                    v2 = (x - f[i - 2][1]) / (ts - f[i - 2][0]) if i > 1 else v
                    still = min(200, ts - next((a for a, z in reversed(f[:i + 1]) if z < x - 8), f[0][0]))
                w = v2 if vu else 6
                pf = forecast(s, x, [h for h, _ in nxt], w, get)
                for j, ((h, dy), (p, kn)) in enumerate(zip(nxt, pf)):
                    cu = min(max((c(ts + h) - x) if c else w * h, 0), 15 * h)
                    X.append([h, v, v2, still, cu, p, kn, min(st[k] - x, 1500) if k < len(st) else 1500, min(st[k + 1] - x, 1500) if k + 1 < len(st) else 1500, min(near, 300), rail(s), lag])
                    y.append(dy)
                    g.append(n)
                    H1.append(j == 0)
                    V.append(vu)
    return np.array(X, float), np.array(y), np.array(g), np.array(H1), np.array(V)


def rep(n, p, y, m):
    a = np.abs(p - y)[m]
    print(f'{n:44s} médiane {np.median(a):5.1f} m   90 % sous {np.quantile(a, .9):5.1f} m   à moins de 50 m : {100 * (a < 50).mean():.0f} %')


HP = dict(loss='absolute_error', max_iter=160, learning_rate=0.1, max_leaf_nodes=15, min_samples_leaf=60)
for past in (True, False):
    X, y, g, H1, V = rows(past)
    p = np.zeros(len(y))
    for a, b in GroupKFold(5).split(X, y, g):
        p[b] = HistGradientBoostingRegressor(**HP).fit(X[a], y[a]).predict(X[b])
    print('allure apprise sur les passages antérieurs' if past else 'allure apprise sur toutes les autres courses', len(T), 'courses', len(y), 'cas')
    ref = 0.5 * X[:, 4] + 0.5 * np.minimum(np.where(X[:, 2] > 0.5, X[:, 2], 5), 15) * X[:, 0]
    for nom, q in (('véhicule suivi', H1 & V), ('première apparition', H1 & ~V)):
        rep(f'  {nom}, ancien calcul (à froid)', ref, y, q)
        rep(f'  {nom}, nouveau modèle', p, y, q)
        print('    biais', round(float(np.median((p - y)[q])), 1))

m = HistGradientBoostingRegressor(**HP).fit(X, y)
trees = []
for it in m._predictors:
    a = []
    for q in it[0].nodes:
        a += [-1, round(float(q['value']), 2), 0, 0] if q['is_leaf'] else [int(q['feature_idx']), float('%.7g' % q['num_threshold']), int(q['left']), int(q['right'])]
    trees.append(a)
cells = []
for q, a in sorted(FS.items()):
    cells += [q[0], q[1], q[2], round(float(a[:, 1].mean()) * 10), int(min(len(a), 20))]
# coordonnées en écarts : fichier plus petit
px = py = 0
for i in range(0, len(cells), 5):
    cells[i], px = cells[i] - px, cells[i]
    cells[i + 1], py = cells[i + 1] - py, cells[i + 1]
out = {'base': round(float(np.ravel(m._baseline_prediction)[0]), 3), 'trees': trees, 'cells': cells, 'n': len(T)}
json.dump(out, open(ROOT + '/data/allure.json', 'w'), separators=(',', ':'))
# cas de contrôle pour les tests Rust
json.dump({'x': X[::max(1, len(X) // 40)].tolist(), 'y': m.predict(X[::max(1, len(X) // 40)]).tolist()}, open(ROOT + '/tests/allure_cas.json', 'w'))
print(len(cells) // 5, 'cases', os.path.getsize(ROOT + '/data/allure.json') // 1024, 'ko')
