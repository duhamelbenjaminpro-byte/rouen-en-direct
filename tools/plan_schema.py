"""Dessine le plan schématique du réseau (angles à 45°, lignes parallèles) et l'écrit dans data/plan.json.

Usage : python3 tools/plan_schema.py DOSSIER_LOOM     (dossier contenant les programmes `loom` et `octi`)

À relancer quand le tracé des lignes change. Le placement des arrêts vient de LOOM (université de Fribourg,
https://github.com/ad-freiburg/loom, licence GPL, utilisé ici comme outil) ; le reste est calculé ici :
raccourcis entre arrêts, centre agrandi, format portrait, tracés décalés côte à côte, côté des étiquettes."""
import heapq,json,math,os,subprocess,sys
from collections import defaultdict,Counter
R=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))+'/data/'
LOOM=sys.argv[1]
d=json.load(open(R+'d.json'));tt=json.load(open(R+'tt.json'))
line={s:k for k,r in d['r'].items() for s in r['s']}
KEEP=[k for k,r in d['r'].items() if r['n'] in ['Métro']+[f'T{i}' for i in range(1,6)]+[f'F{i}' for i in range(1,9)] or (r['n'].isdigit() and int(r['n'])<100)]
# ---------- graphe ----------
O=(49.4405,1.0935)
def xy(la,lo): return ((lo-O[1])*72500,(la-O[0])*111320)
# un nom peut désigner deux lieux éloignés
cl=defaultdict(list);node_of={}
for i,(n,la,lo) in enumerate(d['s']):
    q=xy(la,lo)
    for c in cl[n]:
        if math.dist(c['p'],q)<700: c['m'].append(i);break
    else: c={'p':q,'m':[i],'n':n};cl[n].append(c)
    node_of[i]=(n,cl[n].index(c))
used=Counter()
CI=defaultdict(Counter)
for p in tt['p']:
    k=line.get(p[3])
    if k in KEEP: CI[k][tuple(node_of[i] for i in tt['sq'][p[1]])]+=len(p[5])//3
pat={}
for k in KEEP:
    c=[(n,s) for s,n in CI[k].most_common()]
    # terminus du sens le plus fréquent, puis branches vraiment différentes
    out=[];
    for n,s in c:
        s=[a for i,a in enumerate(s) if i==0 or a!=s[i-1]]
        if n<0.08*sum(CI[k].values()): break
        if out:
            seen=set(x for o in out for x in o)
            new=[a for a in s if a not in seen]
            if len(new)<4: continue
            # même parcours en sens inverse avec quais différents : on ne garde que les vraies branches (extrémité nouvelle)
            if not(s[0] in new or s[-1] in new): continue
        out.append(s)
    pat[k]=out
npos={}
for n,cs in cl.items():
    for j,c in enumerate(cs):
        P=[xy(*d['s'][i][1:3]) for i in c['m']]; npos[(n,j)]=(sum(a for a,_ in P)/len(P),sum(b for _,b in P)/len(P))
E=defaultdict(set)
for k,v in pat.items():
    for s in v:
        for a,b in zip(s,s[1:]):
            if a!=b: E[tuple(sorted((a,b)))].add(k)
L=lambda a,b: math.dist(npos[a],npos[b])
for _ in range(4):
    ch=0
    adj=defaultdict(dict)
    for a,b in E: adj[a][b]=adj[b][a]=L(a,b)
    for (a,b) in sorted(E,key=lambda e:-L(*e)):
        l=L(a,b); D={a:0};pr={};h=[(0,a)]
        while h:
            q,u=heapq.heappop(h)
            if u==b or q>D[u]: 
                if u==b: break
                continue
            for v,w in adj[u].items():
                if {u,v}=={a,b}: continue
                if q+w<D.get(v,1e9) and q+w<l*1.12+30: D[v]=q+w;pr[v]=u;heapq.heappush(h,(q+w,v))
        if b in D and b in pr:
            path=[b]
            while path[-1]!=a: path.append(pr[path[-1]])
            for x,y in zip(path,path[1:]): E[tuple(sorted((x,y)))]|=E[(a,b)]
            del E[(a,b)];del adj[a][b];del adj[b][a];ch+=1
    print('raccourcis remplacés',ch)
    if not ch: break
N=set(x for e in E for x in e)
print(len(N),'arrêts',len(E),'tronçons')
# anamorphose : le centre s'étale, la périphérie se resserre, format portrait
SX,K=0.72,1200
def warp(p):
    r=math.hypot(*p)
    if r<1: return p
    q=6000*math.log1p(r/K)/math.log1p(6000/K)
    return (p[0]/r*q*SX,p[1]/r*q)
ids={n:str(i) for i,n in enumerate(sorted(N))}
fe=[]
def ll(p): return [1.09+p[0]/72500,49.44+p[1]/111320]
for n in sorted(N): fe.append({'type':'Feature','geometry':{'type':'Point','coordinates':ll(warp(npos[n]))},'properties':{'id':ids[n],'station_id':ids[n],'station_label':n[0]}})
for (a,b),ks in sorted(E.items()): fe.append({'type':'Feature','geometry':{'type':'LineString','coordinates':[ll(warp(npos[a])),ll(warp(npos[b]))]},'properties':{'from':ids[a],'to':ids[b],'lines':[{'id':k,'label':d['r'][k]['n'],'color':d['r'][k]['c'].lower()} for k in sorted(ks)]}})
SRC=json.dumps({'type':'FeatureCollection','features':fe})

# ---------- mise en schéma ----------
IDS={ids[n]:[n[0],n[1],*npos[n]] for n in N}
def outil(n,x,*a): return subprocess.run([f'{LOOM}/{n}',*a],input=x,capture_output=True,text=True,check=True).stdout
o=json.loads(outil('loom',outil('octi',outil('loom',SRC),'-g','80%','--pen-45','3','--pen-90','2','--nd-move-pen','0.3')))
N={};E=[]
def m(c): return (math.radians(c[0])*6378137, -math.asinh(math.tan(math.radians(c[1])))*6378137)
for f in o['features']:
    p=f['properties'];c=f['geometry']['coordinates']
    if f['geometry']['type']=='Point': N[p['id']]=[*m(c),p.get('station_id')]
    else: E.append([p['from'],p['to'],[m(q) for q in c],[l['id'] for l in p['lines']]])
x0=min(v[0] for v in N.values());y0=min(v[1] for v in N.values());x1=max(v[0] for v in N.values());y1=max(v[1] for v in N.values())
S=1000/(x1-x0)
T=lambda p:((p[0]-x0)*S,(p[1]-y0)*S)
for v in N.values(): v[0],v[1]=T(v)
for e in E: e[2]=[T(p) for p in e[2]]
def droit(c):
    # octi arrondit les coudes : on retrouve les droites et leurs intersections
    g=[]
    for p,q in zip(c,c[1:]):
        a=math.degrees(math.atan2(q[1]-p[1],q[0]-p[0]))
        if abs(a/45-round(a/45))<.03 and math.dist(p,q)>1.2:
            a=round(a/45)*45
            if g and g[-1][0]%360==a%360: continue
            g.append((a,p,q))
    if len(g)<2: return [c[0],c[-1]]
    o=[c[0]]
    for (a,p,_),(b,q,_) in zip(g,g[1:]):
        u=(math.cos(math.radians(a)),math.sin(math.radians(a)));v=(math.cos(math.radians(b)),math.sin(math.radians(b)))
        den=u[0]*v[1]-u[1]*v[0]
        if abs(den)<.01: continue
        t=((q[0]-p[0])*v[1]-(q[1]-p[1])*v[0])/den
        o.append((p[0]+u[0]*t,p[1]+u[1]*t))
    return o+[c[-1]]
for e in E: e[2]=droit(e[2])
H=(y1-y0)*S; print('taille 1000 x',round(H))
sid={v[2]:k for k,v in N.items() if v[2] is not None}
st={ (v[0],v[1]):sid.get(i) for i,v in IDS.items()}; print('manquants',[k for k,v in st.items() if v is None])
adj=defaultdict(list)
for i,(a,b,c,l) in enumerate(E): adj[a].append((b,i));adj[b].append((a,i))
def L(c): return sum(math.dist(p,q) for p,q in zip(c,c[1:]))
def route(k,a,b):
    D={a:0};pr={};h=[(0,a)]
    while h:
        q,u=heapq.heappop(h)
        if u==b: break
        if q>D[u]: continue
        for v,i in adj[u]:
            if k in E[i][3] and q+L(E[i][2])<D.get(v,1e9): D[v]=q+L(E[i][2]);pr[v]=(u,i);heapq.heappush(h,(D[v],v))
    if b not in pr: return None
    r=[]
    while b!=a: u,i=pr[b];r.append((u,b,i));b=u
    return r[::-1]
PITCH=6.4
SGN=1
def offs(i,k,rev):
    l=E[i][3];n=len(l);p=min(PITCH,40/n) if n>1 else 0
    w=(l.index(k)-(n-1)/2)*p*SGN
    return -w if rev else w
def norm(p,q):
    l=math.dist(p,q);return (-(q[1]-p[1])/l,(q[0]-p[0])/l)
def build(k,s):
    segs=[] # p,q,offset ; stations : (indice de fin de segment)
    stop=[(0,s[0])]
    for a,b in zip(s,s[1:]):
        if st[a]==st[b]: continue
        r=route(k,st[a],st[b])
        if r is None: print('trou',k,a,b);continue
        for u,v,i in r:
            rev=E[i][0]!=u;c=E[i][2][::-1] if rev else E[i][2]
            w=offs(i,k,rev)
            for p,q in zip(c,c[1:]):
                if math.dist(p,q)>.01: segs.append((p,q,w))
        stop.append((len(segs),b))
    P=[];at={0:0}
    mv=lambda p,n,w:(p[0]+n[0]*w,p[1]+n[1]*w)
    P.append(mv(segs[0][0],norm(*segs[0][:2]),segs[0][2]));mark={0:P[0]};ix={0:0}
    for j in range(len(segs)-1):
        (p,q,w),(_,z,w2)=segs[j],segs[j+1];n,n2=norm(p,q),norm(q,z)
        cr=n[0]*n2[1]-n[1]*n2[0];dt=n[0]*n2[0]+n[1]*n2[1]
        if abs(cr)<.05 and dt>0:
            if abs(w-w2)<.05: P.append(mv(q,n,w));ix[j+1]=len(P)-1
            else:
                r=min(6,math.dist(p,q)*.45,math.dist(q,z)*.45);u=((q[0]-p[0])/math.dist(p,q),(q[1]-p[1])/math.dist(p,q))
                a=mv(q,n,w);b=mv(q,n,w2)
                P.append((a[0]-u[0]*r,a[1]-u[1]*r));P.append(((a[0]+b[0])/2,(a[1]+b[1])/2));ix[j+1]=len(P)-1;P.append((b[0]+u[0]*r,b[1]+u[1]*r))
        elif abs(cr)<.05: # demi-tour
            P.append(mv(q,n,w));ix[j+1]=len(P)-1;P.append(mv(q,n2,w2))
        else:
            # intersection des deux droites décalées
            a=mv(q,n,w);b=mv(q,n2,w2);e1=(q[0]-p[0],q[1]-p[1]);e2=(z[0]-q[0],z[1]-q[1])
            den=e1[0]*e2[1]-e1[1]*e2[0];t=((b[0]-a[0])*e2[1]-(b[1]-a[1])*e2[0])/den
            x=(a[0]+e1[0]*t,a[1]+e1[1]*t)
            if math.dist(x,q)<22: P.append(x);ix[j+1]=len(P)-1
            else: P+=[a,q,b];ix[j+1]=len(P)-2
    p,q,w=segs[-1];P.append(mv(q,norm(p,q),w));ix[len(segs)]=len(P)-1
    return P,[(ix[j],b) for j,b in stop]
# ---------- fichier de l'appli ----------
SGN=1
names=sorted(st);nid={n:i for i,n in enumerate(names)}
nodes=[]
lines=[];pos=defaultdict(list)
for k,v in pat.items():
    br=[]
    for s in v:
        P,sp=build(k,[tuple(a) for a in s])
        for i,b in sp: pos[b].append((P[i],k))
        br.append({'p':[round(c,1) for p in P for c in p],'s':[[i,nid[b]] for i,b in sp]})
    lines.append({'k':k,'b':br})
# étiquettes : côté le plus dégagé
sg=[(p,q) for e in E for p,q in zip(e[2],e[2][1:])]
def free(p,a,far=170):
    u=(math.cos(a),math.sin(a));b=far
    for w,z in sg:
        e=(z[0]-w[0],z[1]-w[1]);den=u[0]*e[1]-u[1]*e[0]
        if abs(den)<1e-6: continue
        t=((w[0]-p[0])*e[1]-(w[1]-p[1])*e[0])/den;s=((w[0]-p[0])*u[1]-(w[1]-p[1])*u[0])/den
        if t>4 and -.01<=s<=1.01: b=min(b,t)
    return b
def touch(p):
    r=set()
    for w,z in sg:
        for a,b in((w,z),(z,w)):
            if math.dist(a,p)<2: r.add(round(math.degrees(math.atan2(b[1]-a[1],b[0]-a[0]))/45)%8)
        if math.dist(w,p)>=2 and math.dist(z,p)>=2:
            l=math.dist(w,z);t=((p[0]-w[0])*(z[0]-w[0])+(p[1]-w[1])*(z[1]-w[1]))/l/l
            if 0<t<1 and math.dist((w[0]+(z[0]-w[0])*t,w[1]+(z[1]-w[1])*t),p)<2:
                a=round(math.degrees(math.atan2(z[1]-w[1],z[0]-w[0]))/45)%8;r|={a,(a+4)%8}
    return r
for n in names:
    q=N[st[n]];p=(q[0],q[1]);t=touch(p);ps=[a for a,_ in pos[n]]
    # droite 0, gauche 1, montant à droite 2, descendant à gauche 3
    c=[]
    for code,(a,dirs) in enumerate((( 0,{0}),(math.pi,{4}),(-math.pi/4,{7}),(3*math.pi/4,{3}))):
        bad=len(dirs&t)*400
        c.append((free(p,a)-bad-(25 if code>1 else 0)-(8 if code==1 else 0),code))
    horiz=bool({0,4}&t)
    if horiz: c=[(v+(60 if k>1 else 0),k) for v,k in c]
    far=max(((a,b) for a in ps for b in ps),key=lambda ab:math.dist(*ab)) if ps else (p,p)
    g=IDS[next(i for i,v in IDS.items() if (v[0],v[1])==n)]
    from_ll=(49.4405+g[3]/111320,1.0935+g[2]/72500)
    nodes.append([n[0],round(p[0],1),round(p[1],1),round(from_ll[0],5),round(from_ll[1],5),max(c)[1],[round(c,1) for a in far for c in a],len(set(k for _,k in pos[n]))])

# la Seine, redessinée à la main avec les mêmes angles, entre les bons arrêts
SEINE=[-160,1056,28,1056,250,834,250,582,420,748,509,748,609,848,609,1430,552,1474,478,1392,300,1392,220,1520]
json.dump({'h':round(H),'seine':SEINE,'nodes':nodes,'lines':lines},open(R+'plan.json','w'),separators=(',',':'),ensure_ascii=False)
print(len(nodes),'arrêts,',len(lines),'lignes,',os.path.getsize(R+'plan.json')//1024,'ko')
