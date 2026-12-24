"""Enregistre les positions et horaires en direct du réseau, pour entraîner le modèle de position (modele_positions.py).

Usage : python3 tools/releves.py DUREE_S DOSSIER"""
import json,time,gzip,subprocess,struct,sys,os
OUT=sys.argv[2];os.makedirs(OUT,exist_ok=True)
B='https://gtfs.bus-tracker.fr/gtfs-rt/tcar/'
C='https://api.mrn.cityway.fr/dataflow/vehicle-tc-tr/download?provider=TCAR&dataFormat=gtfs-rt'
def get(u):
    r=subprocess.run(['curl','-s','--compressed','-m','10',u],capture_output=True); return r.stdout
def var(b,i):
    r=s=0
    while 1:
        c=b[i];i+=1;r|=(c&127)<<s;s+=7
        if c<128:return r,i
def msg(b):
    i=0;o={}
    while i<len(b):
        k,i=var(b,i);f,w=k>>3,k&7
        if w==0:v,i=var(b,i)
        elif w==1:v=b[i:i+8];i+=8
        elif w==5:v=struct.unpack('<f',b[i:i+4])[0];i+=4
        else:
            n,i=var(b,i);v=b[i:i+n];i+=n
        o.setdefault(f,[]).append(v)
    return o
seen=set();pos=open(OUT+'/pos.jsonl','a')
t0=time.time();lt=0
while time.time()-t0<float(sys.argv[1]):
    a=time.time()
    try:
        j=json.loads(get(B+'vehicle-positions.json'));n=time.time()
        for e in j.get('entity',[]):
            v=e.get('vehicle');p=v and v.get('position')
            if not p: continue
            r=[0,round(n,1),v['vehicle']['id'].split(':')[-1] if v.get('vehicle') else '',int(v.get('timestamp') or 0),p['latitude'],p['longitude'],(v.get('trip')or{}).get('tripId','')]
            k=(0,r[2],r[3],r[4])
            if k not in seen: seen.add(k);pos.write(json.dumps(r)+'\n')
    except Exception as x: print('bt',x,flush=True)
    try:
        m=msg(get(C));n=time.time()
        for e in m.get(2,[]):
            e=msg(e)
            if 4 not in e: continue
            v=msg(e[4][0]);
            if 2 not in v: continue
            p=msg(v[2][0]);t=msg(v[1][0]) if 1 in v else {};d=msg(v[8][0]) if 8 in v else {}
            r=[1,round(n,1),d.get(1,[b''])[0].decode(),v.get(5,[0])[0],p[1][0],p[2][0],t.get(1,[b''])[0].decode()]
            k=(1,r[2],r[3],r[4])
            if k not in seen: seen.add(k);pos.write(json.dumps(r)+'\n')
    except Exception as x: print('cw',x,flush=True)
    pos.flush()
    if a-lt>14:
        lt=a;b=get(B+'trip-updates.json')
        if b[:1]==b'{': gzip.open(f'{OUT}/tu_{int(time.time())}.gz','wb',4).write(b)
    time.sleep(max(0,4-(time.time()-a)))
