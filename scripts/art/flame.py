"""Ngọn lửa của đuốc trong village.glb. Cách chạy ở README.md cạnh đây."""
import os,random,sys
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from glb import *
j,b=load(sys.argv[1]);o=Out(j,b)
P=[];C=[];I=[]
RAMP=[(0,(5.2,3.0,.8)),(.22,(4.6,2.1,.4)),(.5,(3.6,1.2,.14)),(.8,(2.8,.66,.06)),(1,(2.1,.34,.03))]
def ramp(t):
    for (a,c),(e,d) in zip(RAMP,RAMP[1:]):
        if t<=e:k=(t-a)/(e-a);return tuple(x+(y-x)*k for x,y in zip(c,d))+(1.,)
    return RAMP[-1][1]+(1.,)
def tongue(x,z,y0,h,r,lean,swirl,hot):
    """Một lưỡi lửa: giọt nước thuôn, ngọn uốn."""
    S=12;prof=[(0,.5),(.07,.86),(.16,1.),(.26,1.),(.36,.92),(.47,.8),(.58,.59),(.7,.36),(.83,.17),(.93,.06)];s=len(P)
    def mid(t): return (x+lean[0]*t*t+.022*math.sin(t*5+swirl)*t,z+lean[1]*t*t+.022*math.cos(t*4+swirl)*t)
    for t,k in prof:
        cx,cz=mid(t)
        for q in range(S):
            a=q*math.tau/S+t*1.5+swirl;rr=r*k*(1+.6*max(0,t-.47)*math.sin(3*a+swirl))
            P.append((cx+rr*math.cos(a),y0+h*t,cz+rr*math.sin(a)));C.append(ramp(min(1,hot+t*(1-hot))))
    R=len(prof);cx,cz=mid(1.);P.append((cx,y0+h,cz));C.append(ramp(1));top=len(P)-1
    P.append((x,y0-.012,z));C.append(ramp(hot));bot=len(P)-1
    for row in range(R-1):
        for q in range(S):
            a,c=s+row*S+q,s+row*S+(q+1)%S;I.extend([a,a+S,c,c,a+S,c+S])
    for q in range(S):
        a,c=s+(R-1)*S+q,s+(R-1)*S+(q+1)%S;I.extend([a,top,c]);I.extend([s+q,s+(q+1)%S,bot])
# Ôm trọn phần trên của giỏ sắt (bán kính 0,144) nên không còn nan nào đâm qua lửa.
tongue(0,0,-.115,.64,.2,(.02,-.015),0.,0.)
for a,y,h,r,l in((.6,.0,.36,.08,.07),(2.6,.03,.42,.075,.05),(4.4,-.01,.33,.08,.075)):
    c,s=math.cos(a),math.sin(a);tongue(c*.135,s*.135,y,h,r,(c*l,s*l),a,.12)
m=next(m for m in j['meshes'] if m['name']=='Flame');pr=m['primitives'][0]
pr['attributes']={'POSITION':o.add(P,'VEC3',5126,34962,minmax=True),'NORMAL':o.add([(0.,1.,0.)]*len(P),'VEC3',5126,34962),'TEXCOORD_0':o.add([(0.,0.)]*len(P),'VEC2',5126,34962),'COLOR_0':o.add(C,'VEC4',5126,34962)}
pr['indices']=o.add(I,'SCALAR',5123,34963);o.save(sys.argv[2]);print('flame',len(P),len(I)//3)
