"""Sói: làm mượt da, mọc lông, nanh, vuốt và tô màu. Cách chạy ở README.md cạnh đây."""
import os,random,sys
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from glb import *
random.seed(7)
add=lambda a,b:(a[0]+b[0],a[1]+b[1],a[2]+b[2]); sub=lambda a,b:(a[0]-b[0],a[1]-b[1],a[2]-b[2])
mul=lambda a,s:(a[0]*s,a[1]*s,a[2]*s); dot=lambda a,b:a[0]*b[0]+a[1]*b[1]+a[2]*b[2]
cross=lambda a,b:(a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def nrm(a):
    l=math.sqrt(dot(a,a)); return mul(a,1/l) if l>1e-12 else (0.,1.,0.)
def smooth(a,b,x): t=max(0,min(1,(x-a)/(b-a))); return t*t*(3-2*t)
mix=lambda a,b,t:tuple(x+(y-x)*t for x,y in zip(a,b))
j,b=load(sys.argv[1]); names=[j['nodes'][q]['name'] for q in j['skins'][0]['joints']]
prims=j['meshes'][0]['primitives']
V=[];W=[];F=[];ix={}
for pi,pr in enumerate(prims[:2]):
    a=pr['attributes'];P=read(j,b,a['POSITION']);J=read(j,b,a['JOINTS_0']);Q=read(j,b,a['WEIGHTS_0']);I=read(j,b,pr['indices']);m=[]
    for p,jj,q in zip(P,J,Q):
        k=tuple(round(x,4) for x in p)
        if k not in ix:
            ix[k]=len(V);V.append(p);w={}
            for x,y in zip(jj,q):
                if y>0:w[x]=w.get(x,0)+y
            W.append(w)
        m.append(ix[k])
    for t in range(0,len(I),3):
        f=(m[I[t]],m[I[t+1]],m[I[t+2]])
        if len(set(f))==3:F.append((f,pi))
def subdivide(V,W,F):
    E={}
    for (f,_) in F:
        for k in range(3):
            a,c,o=f[k],f[(k+1)%3],f[(k+2)%3]; E.setdefault((min(a,c),max(a,c)),[]).append(o)
    nb=[set() for _ in V];bd=[set() for _ in V]
    for (a,c),o in E.items():
        nb[a].add(c);nb[c].add(a)
        if len(o)!=2: bd[a].add(c);bd[c].add(a)
    def comb(L):
        p=(0,0,0);w={}
        for i,s in L:
            p=add(p,mul(V[i],s))
            for k,x in W[i].items():w[k]=w.get(k,0)+x*s
        return p,w
    NV=[];NW=[]
    for i in range(len(V)):
        if bd[i]:
            L=[(i,.75)]+[(x,.125) for x in bd[i]] if len(bd[i])==2 else [(i,1)]
        else:
            n=len(nb[i]);be=3/16 if n==3 else 3/(8*n)
            be*=.6   # co ít hơn Loop gốc để giữ tai và chân
            L=[(i,1-n*be)]+[(x,be) for x in nb[i]]
        p,w=comb(L);NV.append(p);NW.append(w)
    M={}
    for (a,c),o in E.items():
        p,w=comb([(a,.375),(c,.375),(o[0],.125),(o[1],.125)] if len(o)==2 else [(a,.5),(c,.5)])
        M[(a,c)]=len(NV);NV.append(p);NW.append(w)
    e=lambda a,c:M[(min(a,c),max(a,c))]
    NF=[]
    for (a,c,d),m in F:
        x,y,z=e(a,c),e(c,d),e(d,a); NF+=[((a,x,z),m),((x,c,y),m),((z,y,d),m),((x,y,z),m)]
    return NV,NW,NF
V,W,F=subdivide(V,W,F)
N=[(0,0,0)]*len(V)
for f,_ in F:
    n=cross(sub(V[f[1]],V[f[0]]),sub(V[f[2]],V[f[0]]))
    for k in f:N[k]=add(N[k],n)
N=[nrm(n) for n in N]
def joint(w,*pre): return sum(x for k,x in w.items() if names[k].startswith(pre))
DARK=(.007,.007,.010);MID=(.030,.027,.030);PALE=(.125,.105,.088)
def noise(p,f): return math.sin(p[0]*f*1.3+math.sin(p[2]*f))*math.sin(p[1]*f*1.7+p[2]*f*.8+1.3)
def coat(p,n,w,light):
    """Lưng sẫm, hông xám, bụng má chân nhạt."""
    legs=joint(w,'Front','Back','IK','FF')-joint(w,'Back')*(w.get(names.index('Back'),0)>0)
    x,y,z=p
    under=smooth(.15,-.75,n[1])*smooth(-1.3,-.3,z)
    c=mix(MID,DARK,smooth(.0,.75,n[1]+.22*noise(p,9)))
    c=mix(c,PALE,.75*under)
    if light:c=mix(c,PALE,.45)
    c=mix(c,mix(MID,PALE,.3),.8*smooth(.62,.35,y))      # cẳng chân
    c=mix(c,DARK,smooth(.13,.03,y))                      # bàn chân sẫm
    if z>.95:                                            # mõm: sống mũi sẫm, hai bên nhạt
        c=mix(c,mix(DARK,PALE,.55*smooth(.5,-.3,n[1])),.85*smooth(1.0,1.12,z))
    if z<-1.2: c=mix(c,DARK,smooth(-1.2,-1.42,z))        # chót đuôi
    if y>1.17 and z>.9: c=mix(c,DARK,.8)                 # tai
    s=1+.25*noise(p,23)
    return mul(c,s)
out=[dict(P=[],N=[],C=[],W=[],I=[]) for _ in range(2)]
def put(o,p,n,c,w):
    o['P'].append(p);o['N'].append(nrm(n));o['C'].append(tuple(max(0,min(1,x)) for x in c)+(1.,))
    o['W'].append(w);return len(o['P'])-1
mp=[{},{}]
for f,m in F:
    for k in f:
        if k not in mp[m]: mp[m][k]=put(out[m],V[k],N[k],coat(V[k],N[k],W[k],m),W[k])
        out[m]['I'].append(mp[m][k])
# ---- búi lông: mỗi búi là một phiến cong có sống giữa, gốc chìm dưới da
def region(p,n,w):
    """(dài, rộng, độ dựng, mật độ) của lông ở đây; None là không mọc."""
    x,y,z=p
    if y<.16: return None
    if math.dist((abs(x),y,z),(.125,1.115,1.045))<.085: return None   # chừa mắt
    if z>.9 and y>1.13: return None if z<1.06 and abs(x)>.07 else (.05,.035,.25,.7)  # tai để trơn, trán ngắn
    if z>1.06: return None                       # mõm trơn
    if joint(w,'Tail')>.5:
        k=smooth(-.45,-.8,z)*(1-.35*smooth(-1.25,-1.45,z)); return (.13+.13*k,.042+.018*k,.34,.95)
    if y<.62 and abs(x)>.05:
        back=smooth(.1,-.6,n[2]); return (.055+.07*back*smooth(.25,.5,y),.034,.2+.12*back,.5)
    if z>.86: return (.085,.05,.38,1.) if n[1]<.55 and y<1.1 else (.06,.042,.25,1.)   # má
    if z>.36:                                    # bờm cổ, ngực
        r=smooth(.36,.6,z); top=smooth(.3,.9,n[1]); chest=smooth(.1,-.6,n[1])
        return (.14+.11*r+.06*top*r+.04*chest,.056+.014*r,.36+.34*top*r+.12*chest,.85)
    top=smooth(.55,.95,n[1]); belly=smooth(-.3,-.8,n[1])
    return (.155+.06*top+.05*belly,.058,.16+.26*top,.74)
def flow(p,n,w):
    x,y,z=p
    if joint(w,'Tail')>.5: d=(0,-.12,-1)
    elif y<.62: d=(0,-1,-.45)
    elif z>.86: d=(.9*(1 if x>0 else -1),-.55,-1.)
    elif z>.36: d=(.1*(1 if x>0 else -1),-.5-.5*smooth(.3,-.5,n[1]),-1.)
    else: d=(0,-.33,-1)
    d=add(d,(random.uniform(-.22,.22),random.uniform(-.22,.22),random.uniform(-.1,.1)))
    return nrm(sub(d,mul(n,dot(d,n))))
area=[];tot=0
for f,m in F:
    c=cross(sub(V[f[1]],V[f[0]]),sub(V[f[2]],V[f[0]]));tot+=math.sqrt(dot(c,c))/2;area.append(tot)
import bisect
taken={};locks=0
def free(p,r):
    k=tuple(int(math.floor(x/.05)) for x in p);R=int(r/.05)+1
    for a in range(-R,R+1):
        for c in range(-R,R+1):
            for d in range(-R,R+1):
                for q in taken.get((k[0]+a,k[1]+c,k[2]+d),()):
                    if sum((x-y)**2 for x,y in zip(p,q))<r*r:return False
    taken.setdefault(k,[]).append(p);return True
for _ in range(26000):
    i=bisect.bisect(area,random.random()*tot)
    if i>=len(F):continue
    (fa,fb,fc),m=F[i];u,v=random.random(),random.random()
    if u+v>1:u,v=1-u,1-v
    t=1-u-v;p=add(add(mul(V[fa],t),mul(V[fb],u)),mul(V[fc],v));n=nrm(add(add(mul(N[fa],t),mul(N[fb],u)),mul(N[fc],v)))
    w={}
    for q,s in((fa,t),(fb,u),(fc,v)):
        for k,x in W[q].items():w[k]=w.get(k,0)+x*s
    r=region(p,n,w)
    if not r:continue
    L,wd,lift,den=r
    if not free(p,wd*.62/den):continue
    L*=random.uniform(.8,1.25);d=flow(p,n,w);side=cross(n,d)
    base=coat(p,n,w,m);tone=random.uniform(.75,1.3)
    root=mul(base,.8*tone);tip=add(mul(base,1.7*tone),mul((.050,.056,.075),.12+smooth(.25,.95,n[1])))
    o=out[0];rows=[]
    for along,width,up,c in((0,1.,-.012,root),(.5,.82,L*lift*.55,mix(root,tip,.45))):
        q=add(add(p,mul(d,L*along)),mul(n,up));row=[]
        for s in(-1,0,1):
            bump=wd*.16*(s==0)
            row.append(put(o,add(add(q,mul(side,s*wd*width/2)),mul(n,bump)),add(n,add(mul(side,s*.3),mul(d,-.12+.3*along))),mul(c,1.05 if s==0 else .95),w))
        rows.append(row)
    e=put(o,add(add(p,mul(d,L)),mul(n,L*lift*.8)),add(n,mul(d,.35)),tip,w)
    for k in(0,1):
        a,c=rows[0][k],rows[0][k+1];x,y=rows[1][k],rows[1][k+1]
        o['I']+=[a,c,x,c,y,x]; o['I']+=[x,y,e]
    locks+=1
# ---- nanh và vuốt
def spike(p,d,r,col,w,o=out[0]):
    d3=nrm(d);s=nrm(cross(d3,(1,.2,.1)));u=cross(d3,s);ring=[]
    for k in range(5):
        a=k*math.tau/5;q=add(mul(s,math.cos(a)),mul(u,math.sin(a)));ring.append(put(o,add(p,mul(q,r)),q,col,w))
    e=put(o,add(p,d),d3,col,w)
    for k in range(5):o['I']+=[ring[k],ring[(k+1)%5],e]
hd={names.index('Head'):1.}
for s in(-1,1):
    spike((s*.047,.985,1.20),(s*.004,-.052,.006),.0105,(.72,.66,.52),hd)
    spike((s*.055,.985,1.155),(s*.004,-.03,.0),.008,(.72,.66,.52),hd)
paws={}
for p,w in zip(V,W):
    if p[1]<.05:paws.setdefault((p[0]>0,p[2]>0),[]).append((p,w))
for k,ps in paws.items():
    zf=max(p[2] for p,_ in ps);x0=min(p[0] for p,_ in ps);x1=max(p[0] for p,_ in ps)
    w=max(ps,key=lambda t:t[0][2])[1]
    for q in range(4):
        x=x0+(x1-x0)*(.17+.22*q);spike((x,.032,zf-.018-.012*(q in(0,3))),(0,-.026,.052),.0095,(.03,.027,.025),w)
o=Out(j,b)
for m,pr in enumerate(prims[:2]):
    g=out[m];J=[];Q=[]
    for w in g['W']:
        t=sorted(w.items(),key=lambda x:-x[1])[:4];s=sum(x for _,x in t);t+=[(0,0.)]*(4-len(t))
        J.append(tuple(k for k,_ in t));Q.append(tuple(x/s for _,x in t))
    pr['attributes']={'POSITION':o.add(g['P'],'VEC3',5126,34962,minmax=True),'NORMAL':o.add(g['N'],'VEC3',5126,34962),
     'COLOR_0':o.add([tuple(int(round(x*65535)) for x in c) for c in g['C']],'VEC4',5123,34962,True),
     'JOINTS_0':o.add(J,'VEC4',5121,34962),'WEIGHTS_0':o.add([tuple(int(round(x*65535)) for x in q) for q in Q],'VEC4',5123,34962,True)}
    pr['indices']=o.add(g['I'],'SCALAR',5125,34963)
# mũi, mắt đen: chỉ làm mượt
for pr in prims[2:]:
    P=read(j,b,pr['attributes']['POSITION']);I=read(j,b,pr['indices']);S={}
    for t in range(0,len(I),3):
        a,c,d=(P[x] for x in I[t:t+3]);n=cross(sub(c,a),sub(d,a))
        for q in(a,c,d):
            k=tuple(round(x,4) for x in q);S[k]=add(S.get(k,(0,0,0)),n)
    pr['attributes']['NORMAL']=o.add([nrm(S[tuple(round(x,4) for x in q)]) for q in P],'VEC3',5126,34962)
j['meshes'][0]['name']='Wolf'
o.save(sys.argv[2])
print('búi',locks,'đỉnh',[len(g['P']) for g in out],'tam giác',[len(g['I'])//3 for g in out])
