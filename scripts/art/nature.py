"""Cỏ: dựng lại từng khóm cho mềm và thấp. Cách chạy ở README.md cạnh đây."""
import os,random,sys
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from glb import *
random.seed(11)
j,b=load(sys.argv[1]);o=Out(j,b)
for m in j['meshes']:
    if not m['name'].startswith('Grass'):continue
    dry=m['name']=='Grass2'
    pr=m['primitives'][0];U=sorted({round(t[0],2) for t in read(j,b,pr['attributes']['TEXCOORD_0'])})
    P=[];N=[];C=[];UV=[];I=[]
    tufts=[]
    while len(tufts)<30:
        # dày ở giữa, thưa dần ra mép
        r=1.35*random.random()**.75;a=random.uniform(0,math.tau);q=(r*math.cos(a)*1.15,r*math.sin(a)*.85)
        if all(math.dist(q,t)>.13 for t in tufts):tufts.append(q)
    for x,z in tufts:
        far=math.hypot(x,z)/1.5;tall=(.24-.11*far)*random.uniform(.75,1.15);u=random.choice(U[:3] if random.random()<(.22 if dry else .02) else U[3:]);yaw=random.uniform(0,math.tau)
        for k in range(4):
            a=yaw+k*math.tau/4+random.uniform(-.4,.4);h=tall*random.uniform(.65,1.1);lean=h*random.uniform(.25,.75);w=random.uniform(.013,.02)
            dx,dz=math.cos(a),math.sin(a);sx,sz=-dz,dx;bx,bz=x+dx*.025,z+dz*.025;s=len(P);tone=random.uniform(.85,1.08)
            for f,wd,up in((0,1.,-.01),(.38,.85,.62)):
                for e in(-1,1):
                    P.append((bx+dx*lean*f+sx*w*wd*e,h*up,bz+dz*lean*f+sz*w*wd*e));UV.append((u,.98-.9*max(0,up)));c=(.56+.3*max(0,up))*tone;C.append((c,c,c,1.))
            P.append((bx+dx*lean,h,bz+dz*lean));UV.append((u,.06));c=min(1.,.98*tone);C.append((c,c,c,1.))
            n=(dx*.12,.99,dz*.12);l=math.sqrt(sum(t*t for t in n));N+=[tuple(t/l for t in n)]*5
            I+=[s,s+1,s+2,s+1,s+3,s+2,s+2,s+3,s+4]
    pr['attributes']={'POSITION':o.add(P,'VEC3',5126,34962,minmax=True),'NORMAL':o.add(N,'VEC3',5126,34962),'TEXCOORD_0':o.add(UV,'VEC2',5126,34962),'COLOR_0':o.add([tuple(int(min(1,x)*255) for x in c) for c in C],'VEC4',5121,34962,True)}
    pr['indices']=o.add(I,'SCALAR',5123,34963);print(m['name'],len(P),len(I)//3,U[:30])
o.save(sys.argv[2])
