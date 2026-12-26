"""Apprend à placer un bus entre deux relevés GPS, d'après des relevés enregistrés par releves.py.

Usage :
  python3 tools/modele_positions.py compacter DOSSIER       résume un enregistrement brut dans DOSSIER/passages.json.gz
  python3 tools/modele_positions.py DOSSIER [DOSSIER…]      réentraîne et écrit data/allure.json si le résultat est meilleur

Le résumé ne dépend plus des numéros de course (le réseau les change à chaque export) : il sert encore des semaines après.

Deux ingrédients :
- l'allure habituelle (secondes pour 20 m) de chaque case de rue de 40 m et de chaque cap, arrêts et feux compris ;
- de petits arbres de décision qui combinent cette allure, la vitesse récente du bus, l'horaire en direct, son retard
  et la distance aux prochains arrêts.

Contrôle avant d'écrire : le nouveau modèle et celui en service sont comparés sur la dernière journée enregistrée,
qu'aucun des deux n'a vue. Le modèle en service reste en place s'il fait aussi bien."""
import bisect, glob, gzip, json, math, os, random, sys, time
from collections import defaultdict
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SORTIE = ROOT + '/data/allure.json'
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


# ---------- relevés bruts vers passages ----------
def compacter(D):
    global TU, tts
    fx, tr, T, TU = {}, defaultdict(list), [], []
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
            out.append((ts, round(max(x, out[-1][1] if out else x), 1)))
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
    out = []
    for t, s, f in T:
        cu = []
        for i, (ts, x) in enumerate(f[:-1]):
            c, lag = curve(t, s, ts + 18, ts, x)
            cu.append([round(lag), [round(c(b) - x, 1) for b, _ in f[i + 1:i + 5]] if c else None])
        out.append({'s': s, 'len': round(geo(s)[1][-1]), 'st': [round(q, 1) for q in stops(s)], 'rail': bool(rail(s)), 'fx': f, 'cu': cu})
    with gzip.open(D + '/passages.json.gz', 'wt') as h:
        json.dump(out, h, separators=(',', ':'))
    print(len(out), 'courses,', sum(len(c['fx']) for c in out), 'relevés')
    return out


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
def allures(T):
    F = defaultdict(dict)
    for n, c in enumerate(T):
        f, s = c['fx'], c['s']
        xs = np.array([a[1] for a in f], float) + np.arange(len(f)) * 1e-6
        ts = np.array([a[0] for a in f], float)
        k0, k1 = int(xs[0] // STEP) + 1, int(xs[-1] // STEP)
        if k1 > k0:
            e = np.interp(np.arange(k0, k1 + 1) * float(STEP), xs, ts)
            for k in range(k0, k1):
                F[cell(s, k)].setdefault(n, []).append(min(e[k - k0 + 1] - e[k - k0], 90))
    # par case : somme, nombre, et valeur de chaque course (pour l'exclure de sa propre prévision)
    o = {}
    for q, v in F.items():
        m = {n: sum(l) / len(l) for n, l in v.items()}
        o[q] = (sum(m.values()), len(m), m)
    return o


def sans(FS, n=None):
    """Allure d'une case, sans la course n."""
    def get(q):
        a = FS.get(q)
        if a is None:
            return None
        x, k = a[0], a[1]
        if n in a[2]:
            x, k = x - a[2][n], k - 1
        return (x / k, k) if k else None
    return get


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


def rows(T, qui, get):
    """Cas d'apprentissage des courses `qui` ; get(n) : allures à utiliser pour la course n."""
    X, y, g, H1 = [], [], [], []
    for n in qui:
        c = T[n]
        s, f, st, lu = c['s'], c['fx'], c['st'], get(n)
        for i in range(len(f) - 1):
            ts, x = f[i]
            lag, cus = c['cu'][i]
            lag = lag if lag == 999 else max(-600, min(600, lag))
            nxt = [(b - ts, z - x, cus[j] if cus else None) for j, (b, z) in enumerate(f[i + 1:i + 5]) if 8 <= b - ts <= 100]
            if not nxt:
                continue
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
                    still = min(200, ts - next((a for a, z in reversed(f[max(0, i - 8):i + 1]) if z < x - 8), f[max(0, i - 8)][0]))
                w = v2 if vu else 6
                pf = forecast(s, x, [q[0] for q in nxt], w, lu)
                for j, ((h, dy, cu), (p, kn)) in enumerate(zip(nxt, pf)):
                    cu = min(max(w * h if cu is None else cu, 0), 15 * h)
                    X.append([h, v, v2, still, cu, p, kn, min(st[k] - x, 1500) if k < len(st) else 1500, min(st[k + 1] - x, 1500) if k + 1 < len(st) else 1500, min(near, 300), c['rail'], lag])
                    y.append(dy)
                    g.append(n)
                    H1.append(j == 0)
    return np.array(X, float), np.array(y), np.array(g), np.array(H1)


def ecart(nom, p, y, m):
    a = np.abs(p - y)[m]
    r = (float(np.median(a)), float(np.quantile(a, .9)))
    print(f'  {nom:16s} médiane {r[0]:5.1f} m   90 % sous {r[1]:5.1f} m   à moins de 50 m : {100 * (a < 50).mean():.0f} %')
    return r


def exporter(m, FS, n):
    trees, cells = [], []
    for it in m._predictors:
        a = []
        for q in it[0].nodes:
            a += [-1, round(float(q['value']), 2), 0, 0] if q['is_leaf'] else [int(q['feature_idx']), float('%.7g' % q['num_threshold']), int(q['left']), int(q['right'])]
        trees.append(a)
    # coordonnées en écarts : fichier plus petit
    px = py = 0
    for q, a in sorted(FS.items()):
        cells += [q[0] - px, q[1] - py, q[2], round(a[0] / a[1] * 10), min(a[1], 20)]
        px, py = q[0], q[1]
    return {'base': round(float(np.ravel(m._baseline_prediction)[0]), 3), 'trees': trees, 'cells': cells, 'n': n}


def lire(o):
    """Allures et arbres d'un modèle exporté : exactement ce que fait l'appli."""
    al, x, y = {}, 0, 0
    c = o['cells']
    for i in range(0, len(c), 5):
        x += c[i]
        y += c[i + 1]
        al[(x, y, c[i + 2])] = (c[i + 3] / 10, c[i + 4])

    def predire(X):
        r = np.full(len(X), o['base'], float)
        ix = np.arange(len(X))
        for a in o['trees']:
            a = np.array(a).reshape(-1, 4)
            n = np.zeros(len(X), int)
            while True:
                k = a[n, 0].astype(int)
                b = k >= 0
                if not b.any():
                    break
                n = np.where(b, np.where(X[ix, np.maximum(k, 0)] <= a[n, 1], a[n, 2], a[n, 3]).astype(int), n)
            r += a[n, 1]
        return r
    return al, predire


HP = dict(loss='absolute_error', max_iter=160, learning_rate=0.1, max_leaf_nodes=15, min_samples_leaf=60, random_state=0)
MAXI = 4000  # courses utilisées pour les arbres (l'allure des rues, elle, utilise tout)


def apprendre(T):
    from sklearn.ensemble import HistGradientBoostingRegressor
    FS = allures(T)
    qui = list(range(len(T)))
    random.Random(0).shuffle(qui)
    X, y, _, _ = rows(T, sorted(qui[:MAXI]), lambda n: sans(FS, n))
    m = HistGradientBoostingRegressor(**HP).fit(X, y)
    return m, FS, X


def main(dossiers):
    T = []
    for D in dossiers:
        f = D + '/passages.json.gz'
        T += json.load(gzip.open(f, 'rt')) if os.path.exists(f) else compacter(D)
    # un tracé modifié depuis l'enregistrement fausserait les distances
    T = [c for c in T if c['s'] < len(d['sh']) and abs(geo(c['s'])[1][-1] - c['len']) < 5]
    jour = lambda c: time.strftime('%Y-%m-%d', time.gmtime(c['fx'][0][0]))
    jours = sorted({jour(c) for c in T})
    print(len(T), 'courses,', len(jours), 'jours :', ', '.join(jours))
    if len(jours) < 2:
        print('Il faut au moins deux jours de relevés pour juger le nouveau modèle : rien à changer pour l\'instant.')
        return
    ancien, neuf = [c for c in T if jour(c) != jours[-1]], [c for c in T if jour(c) == jours[-1]]
    if len(ancien) < 300 or len(neuf) < 100:
        print('Trop peu de courses pour juger le nouveau modèle : rien à changer pour l\'instant.')
        return
    m, FS, _ = apprendre(ancien)
    res = []
    print('Essai sur le', jours[-1], ':', len(neuf), 'courses jamais vues')
    for nom, o in (('en service', json.load(open(SORTIE))), ('nouveau', exporter(m, FS, len(ancien)))):
        al, predire = lire(o)
        X, y, _, H1 = rows(neuf, range(len(neuf)), lambda n: al.get)
        res.append(ecart(nom, predire(X), y, H1))
    if not (res[1][0] < res[0][0] - 0.3 and res[1][1] < res[0][1] * 1.03):
        print('Pas mieux : le modèle en service reste en place.')
        return
    m, FS, X = apprendre(T)
    json.dump(exporter(m, FS, len(T)), open(SORTIE, 'w'), separators=(',', ':'))
    # cas de contrôle pour les tests Rust
    X = X[::max(1, len(X) // 40)]
    json.dump({'x': X.tolist(), 'y': m.predict(X).tolist()}, open(ROOT + '/tests/allure_cas.json', 'w'))
    print('Nouveau modèle écrit :', len(FS), 'portions de rue,', os.path.getsize(SORTIE) // 1024, 'ko')


if __name__ == '__main__':
    if sys.argv[1] == 'compacter':
        compacter(sys.argv[2])
    else:
        main(sys.argv[1:])
