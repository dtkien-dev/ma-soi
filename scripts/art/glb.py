"""Đọc và ghi GLB, chỉ dùng thư viện có sẵn của Python."""
import json,struct,math
CT={5120:('b',1),5121:('B',1),5122:('h',2),5123:('H',2),5125:('I',4),5126:('f',4)}
NC={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4,'MAT4':16}
def load(p):
    d=open(p,'rb').read(); n=struct.unpack('<I',d[12:16])[0]; j=json.loads(d[20:20+n]); b=d[20+n+8:]
    return j,b
def read(j,b,i):
    a=j['accessors'][i]; v=j['bufferViews'][a['bufferView']]; f,s=CT[a['componentType']]; n=NC[a['type']]
    o=v.get('byteOffset',0)+a.get('byteOffset',0); st=v.get('byteStride',s*n)
    k={'b':127,'B':255,'h':32767,'H':65535}.get(f,1) if a.get('normalized') else 1
    r=[struct.unpack_from('<%d%s'%(n,f),b,o+q*st) for q in range(a['count'])]
    if k!=1: r=[tuple(x/k for x in t) for t in r]
    return [t[0] for t in r] if n==1 else r
class Out:
    def __init__(s,j,b): s.j=j; s.b=bytearray(b)
    def add(s,data,typ,ct,target=None,norm=False,minmax=False):
        f,_=CT[ct]; n=NC[typ]
        while len(s.b)%4: s.b.append(0)
        o=len(s.b); flat=data if n==1 else [x for t in data for x in t]
        s.b+=struct.pack('<%d%s'%(len(flat),f),*flat)
        v={'buffer':0,'byteOffset':o,'byteLength':len(s.b)-o}
        if target: v['target']=target
        s.j['bufferViews'].append(v)
        a={'bufferView':len(s.j['bufferViews'])-1,'componentType':ct,'count':len(data),'type':typ}
        if norm: a['normalized']=True
        if minmax: a['min']=[min(t[k] for t in data) for k in range(n)]; a['max']=[max(t[k] for t in data) for k in range(n)]
        s.j['accessors'].append(a); return len(s.j['accessors'])-1
    def save(s,p):
        # bỏ accessor và đoạn dữ liệu không còn ai dùng
        j=s.j; used=[]
        def use(h,k):
            if k in h: used.append((h,k))
        for m in j['meshes']:
            for pr in m['primitives']:
                for k in pr['attributes']: use(pr['attributes'],k)
                use(pr,'indices')
        for sk in j.get('skins',[]): use(sk,'inverseBindMatrices')
        for an in j.get('animations',[]):
            for sm in an['samplers']: use(sm,'input'); use(sm,'output')
        nb=bytearray(); acc=[]; views=[]; seen={}
        for h,k in used:
            i=h[k]
            if i not in seen:
                a=dict(j['accessors'][i]); v=j['bufferViews'][a['bufferView']]; f,sz=CT[a['componentType']]; n=NC[a['type']]
                st=v.get('byteStride',sz*n); o=v.get('byteOffset',0)+a.pop('byteOffset',0)
                raw=b''.join(bytes(s.b[o+q*st:o+q*st+sz*n]) for q in range(a['count']))
                tgt=v.get('target'); pad=(-sz*n)%4 if tgt==34962 else 0
                if pad: raw=b''.join(raw[q*sz*n:(q+1)*sz*n]+b'\0'*pad for q in range(a['count']))
                while len(nb)%4: nb.append(0)
                nv={'buffer':0,'byteOffset':len(nb),'byteLength':len(raw)}
                if tgt: nv['target']=tgt
                if pad: nv['byteStride']=sz*n+pad
                nb+=raw; views.append(nv); a['bufferView']=len(views)-1; acc.append(a); seen[i]=len(acc)-1
            h[k]=seen[i]
        for im in j.get('images',[]):
            v=j['bufferViews'][im['bufferView']]; o=v.get('byteOffset',0)
            while len(nb)%4: nb.append(0)
            views.append({'buffer':0,'byteOffset':len(nb),'byteLength':v['byteLength']}); nb+=s.b[o:o+v['byteLength']]; im['bufferView']=len(views)-1
        while len(nb)%4: nb.append(0)
        j['accessors']=acc; j['bufferViews']=views; j['buffers']=[{'byteLength':len(nb)}]
        t=json.dumps(j,separators=(',',':')).encode(); t+=b' '*(-len(t)%4)
        open(p,'wb').write(struct.pack('<III',0x46546C67,2,28+len(t)+len(nb))+struct.pack('<II',len(t),0x4E4F534A)+t+struct.pack('<II',len(nb),0x4E4942)+nb)
