"""Generate Motion Stage, a synthetic Tramavelo benchmark fixture (stdlib only)."""
import json, math, struct
from pathlib import Path
from math import sin,cos,pi,sqrt
D=Path(__file__).parent

def unit(v):
 s=sqrt(sum(x*x for x in v))
 return [x/s for x in v]
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
def quat(axis,a):return [*(x*sin(a/2) for x in unit(axis)),cos(a/2)]
def add(a,b):return [x+y for x,y in zip(a,b)]
def sub(a,b):return [x-y for x,y in zip(a,b)]
def as_quat(a,b,c):
 # Camera local axes in world, columns a, b, c.
 v=a[0]+b[1]+c[2]
 if v>0:
  s=2*sqrt(v+1);return [(b[2]-c[1])/s,(c[0]-a[2])/s,(a[1]-b[0])/s,s/4]
 # This demo's camera is always in the +Z hemisphere.
 raise ValueError('camera orientation outside demo range')
def camera(p,focus):
 z=unit(sub(p,focus));x=unit(cross([0,1,0],z));y=cross(z,x);return as_quat(x,y,z)

class Scene:
 def __init__(self):
  self.data=bytearray(); self.d={'asset':{'version':'2.0','generator':'Tramavelo original example generator'},'scene':0,'scenes':[{'nodes':[]}],'nodes':[],'buffers':[],'bufferViews':[],'accessors':[],'meshes':[],'materials':[], 'cameras':[{'type':'perspective','perspective':{'aspectRatio':16/9,'yfov':0.61,'znear':0.12,'zfar':65}}], 'animations':[{'name':'Motion','samplers':[],'channels':[]}]}
 def acc(self,values,kind,t='f',target=None):
  width={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4}[kind]
  n=[[v] if width==1 else v for v in values]
  binary=struct.pack('<'+t*sum(map(len,n)),*(x for v in n for x in v));self.data.extend(b'\0'*((-len(self.data))%4));start=len(self.data);self.data.extend(binary)
  v={'buffer':0,'byteOffset':start,'byteLength':len(binary)}
  if target:v['target']=target
  i=len(self.d['bufferViews']);self.d['bufferViews'].append(v)
  a={'bufferView':i,'componentType':{'f':5126,'H':5123}[t],'count':len(n),'type':kind,'min':[min(v[i] for v in n) for i in range(width)],'max':[max(v[i] for v in n) for i in range(width)]}
  self.d['accessors'].append(a);return len(self.d['accessors'])-1
 def mat(self,name,base,metal,rough,em=None):
  a={'name':name,'pbrMetallicRoughness':{'baseColorFactor':[*base,1.0],'metallicFactor':metal,'roughnessFactor':rough}}
  if em:a['emissiveFactor']=em
  self.d['materials'].append(a);return len(self.d['materials'])-1
 def mesh(self,name,p,n,f,m):
  a=self.acc(p,'VEC3',target=34962);b=self.acc(n,'VEC3',target=34962);q=self.acc(f,'SCALAR','H',34963)
  self.d['meshes'].append({'name':name,'primitives':[{'attributes':{'POSITION':a,'NORMAL':b},'indices':q,'material':m}]});return len(self.d['meshes'])-1
 def node(self,name,mesh=None,translation=None,rotation=None,scale=None,cam=None,parent=None):
  idx=len(self.d['nodes']);n={'name':name};self.d['nodes'].append(n)
  if parent is None:self.d['scenes'][0]['nodes'].append(idx)
  else:self.d['nodes'][parent].setdefault('children',[]).append(idx)
  for k,v in [('mesh',mesh),('translation',translation),('rotation',rotation),('scale',scale),('camera',cam)]:
   if v is not None:n[k]=v
  return idx
 def anim(self,node,path,values,length=4.):
  n=len(values);a=self.acc([length*i/(n-1) for i in range(n)],'SCALAR');b=self.acc(values,'VEC4' if path=='rotation' else 'VEC3')
  clip=self.d['animations'][0];clip['channels'].append({'sampler':len(clip['samplers']),'target':{'node':node,'path':path}});clip['samplers'].append({'input':a,'output':b,'interpolation':'LINEAR'})
 def write(self,name):
  self.data.extend(b'\0'*((-len(self.data))%4));self.d['buffers']=[{'byteLength':len(self.data)}]
  raw=json.dumps(self.d,separators=(',',':')).encode();raw+=b' '*((-len(raw))%4)
  (D/f'{name}.glb').write_bytes(struct.pack('<4sIIII',b'glTF',2,28+len(raw)+len(self.data),len(raw),0x4E4F534A)+raw+struct.pack('<II',len(self.data),0x004E4942)+self.data)

def cube(scene,name,material):
 faces=[((1,0,0),(0,1,0),(0,0,1)),((-1,0,0),(0,-1,0),(0,0,1)),((0,1,0),(0,0,1),(1,0,0)),((0,-1,0),(0,0,-1),(1,0,0)),((0,0,1),(1,0,0),(0,1,0)),((0,0,-1),(-1,0,0),(0,1,0))]
 p=[];n=[];ix=[]
 for w,u,v in faces:
  j=len(p)
  for a,b in [(-1,-1),(1,-1),(1,1),(-1,1)]:p.append([(w[t]+a*u[t]+b*v[t])*0.5 for t in range(3)]);n.append(w)
  ix.extend(j+k for k in (0,1,2,0,2,3))
 return scene.mesh(name,p,n,ix,material)

def surface(scene,name,material,rad,tube=None,longitude=56,latitude=20):
 p=[];n=[];ix=[]
 for i in range(longitude+1):
  for j in range(latitude+1):
   a=2*pi*i/longitude; b=(2*pi if tube else pi)*j/latitude
   if tube:
    n.append((cos(a)*cos(b),sin(b),sin(a)*cos(b)));p.append(((rad+tube*cos(b))*cos(a),tube*sin(b),(rad+tube*cos(b))*sin(a)))
   else:
    v=(cos(a)*sin(b),cos(b),sin(a)*sin(b));n.append(v);p.append(tuple(rad*x for x in v))
 for i in range(longitude):
  for j in range(latitude):
   a=i*(latitude+1)+j;b=a+latitude+1
   if tube:ix.extend((a,a+1,b,b,a+1,b+1))
   else:ix.extend((a,b,a+1,b,b+1,a+1))
 return scene.mesh(name,p,n,ix,material)

def lights(name,items):
 def each(x):
  label,pos,target,power,tint,w,h=x
  return {'name':label,'position_m_gltf':pos,'direction_gltf':unit(sub(target,pos)),'shape':'RECTANGLE','size_m':w,'size_y_m':h,'linear_rgb':tint,'power_w_blender':power}
 data={'formats':[{'camera':{'name':'Camera'},'area_lights_and_proxies':[each(x) for x in items]}]}
 (D/f'{name}.lights.json').write_text(json.dumps(data,indent=2)+'\n')

import argparse
import zlib
parser=argparse.ArgumentParser();parser.add_argument("--textured",action="store_true");A=parser.parse_args();name="motion-stage-textured" if A.textured else "motion-stage"

def png_rgb(width, height, fun):
 def chunk(t, p):
  return struct.pack('>I',len(p))+t+p+struct.pack('>I',zlib.crc32(t+p))
 rows=bytearray()
 for y in range(height):
  rows.append(0)
  for x in range(width):rows.extend(fun(x,y))
 return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',width,height,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(rows,9))+chunk(b'IEND',b'')

def add_tex(scene, image):
 n=len(scene.d.get('images',[]));scene.data.extend(b'\0'*((-len(scene.data))%4));off=len(scene.data);scene.data.extend(image)
 v=len(scene.d['bufferViews']);scene.d['bufferViews'].append({'buffer':0,'byteOffset':off,'byteLength':len(image)})
 scene.d.setdefault('images',[]).append({'bufferView':v,'mimeType':'image/png'});scene.d.setdefault('textures',[]).append({'source':n});return n

def add_uv(scene, mesh, entries):
 prim=scene.d['meshes'][mesh]['primitives'][0]
 assert scene.d['accessors'][prim['attributes']['POSITION']]['count']==len(entries)
 prim['attributes']['TEXCOORD_0']=scene.acc(entries,'VEC2',target=34962)

s=Scene();s.d['asset']['generator']='Motion Stage deterministic synthetic benchmark';s.d['cameras'][0]['perspective'].update(aspectRatio=9/16,yfov=.79,zfar=65)
mat=[s.mat('Steel teal',(.11,.38,.45),.28,.73),s.mat('Tarnished steel',(.22,.31,.32),.25,.56),s.mat('Warm polymer',(.46,.31,.16),.05,.78),s.mat('Charcoal',(.08,.11,.15),.13,.83)]
normal=add_tex(s,png_rgb(64,64,lambda x,y:(int(128+18*sin(pi*x/8)),int(128+15*cos(pi*y/8)),253)))
for m in mat:s.d['materials'][m]['normalTexture']={'index':normal,'scale':.45}
if A.textured:
 base=add_tex(s,png_rgb(64,64,lambda x,y:tuple(167+int(18*cos(pi*x/16)*cos(pi*y/16))+d for d in (27,12,4))))
 orm=add_tex(s,png_rgb(64,64,lambda x,y:(215+((x^y)&31),188+((x+2*y)&31),136+((2*x+y)&31))))
 for m in mat:
  t=s.d['materials'][m];t['pbrMetallicRoughness']['baseColorTexture']={'index':base};t['pbrMetallicRoughness']['metallicRoughnessTexture']={'index':orm};t['occlusionTexture']={'index':orm,'strength':.45}

box=cube(s,'Large surfaces',mat[3]);add_uv(s,box,[(0,0),(2,0),(2,2),(0,2)]*6)
s.node('Rear surface',box,(0,0,-.9),scale=(9,12,.12));s.node('Ground surface',box,(0,-3.1,1.0),scale=(14,.13,10));
for j,z in enumerate((-.45,-.54,-.63)):
 plate=surface(s,'Backing relief',mat[1],.66,.045,104,26);add_uv(s,plate,[(i/104,k/26) for i in range(105) for k in range(27)]);
 for i in range(18):
  x=(i%3-1)*1.05;y=(i//3-2.5)*.94;s.node(f'Back relief {j}-{i}',plate,(x,y,z),rotation=quat((1,0,0),1.57+.17*j),scale=(1.,1.,1.))
for n,(r,tube,j,m) in enumerate(((1.27,.12,0,0),(.97,.14,1,2),(.75,.11,2,1),(.50,.085,3,0))):
 ring=surface(s,'Front ring '+str(n),mat[m],r,tube,156,48);add_uv(s,ring,[(i/156,k/48) for i in range(157) for k in range(49)]);
 j0=s.node(f'Skeleton {n} root');j1=s.node(f'Skeleton {n} hinge',parent=j0); s.d.setdefault('skins',[]).append({'joints':[j0,j1],'skeleton':j0});
 prim=s.d['meshes'][ring]['primitives'][0]; nverts=(157*49); a=[max(0.,min(1.,.5+.48*sin(2*pi*k/48))) for i in range(157) for k in range(49)];
 prim['attributes']['JOINTS_0']=s.acc([(0,1,0,0)]*nverts,'VEC4','H',34962);prim['attributes']['WEIGHTS_0']=s.acc([(1-w,w,0,0) for w in a],'VEC4',target=34962)
 node=s.node(f'Floating ring {n}',ring);s.d['nodes'][node]['skin']=n
 s.anim(j0,'rotation',[quat((1,.2,.4),1.36 + j*.16 + .18*sin(k*pi/9)) for k in range(17)],length=2.)
 s.anim(j1,'rotation',[quat((.5,0,1),.17*cos(k*pi/11+j)) for k in range(17)],length=2.)
q=[(.55*sin(k*pi/16),.8+.08*cos(k*pi/7),8.4-.039*k) for k in range(17)]; focus=(0,0,0); cam=s.node('Camera',cam=0,translation=q[0],rotation=camera(q[0],focus));s.anim(cam,'translation',q,length=2.);s.anim(cam,'rotation',[camera(x,focus) for x in q],length=2.);s.write(name);
lights(name,[
 ('Warm key',(-2.7,2.9,-.6),(0,0,0),130,(1,.57,.14),2.3,2.0),('Blue fill',(2.6,2.9,3.3),(0,0,0),280,(.39,.71,1),2.8,2.1),('Off axis fill',(2.9,-1.4,1.6),(1,-1,0),155,(.54,.84,.90),2.4,1.4),('Low edge',(-2.1,-1.0,2.4),(0,0,0),110,(.83,.59,.38),1.5,2.2)])
