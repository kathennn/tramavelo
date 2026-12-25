"""Generate Lattice Array, a synthetic Tramavelo benchmark fixture (stdlib only)."""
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

import zlib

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

s=Scene(); s.d['asset']['generator']='Lattice Array deterministic synthetic benchmark';s.d['cameras'][0]['perspective'].update(aspectRatio=9/16,yfov=.80,zfar=65)
rock=s.mat('Pale ceramic',(.60,.52,.35),.04,.58); teal=s.mat('Glazed cyan',(.17,.58,.64),.31,.43); fl=s.mat('Slate bed',(.24,.29,.40),.04,.65); red=s.mat('Enamel red',(.62,.21,.16),.37,.50)
normal=add_tex(s,png_rgb(64,64,lambda x,y:(int(128+21*sin(pi*x/8)),int(128+19*cos(pi*y/8)),252)))
base=add_tex(s,png_rgb(64,64,lambda x,y:tuple(max(0,min(255,150+int(40*cos(pi*x/16)*cos(pi*y/16))+d)) for d in (38,-13,5))))
orm=add_tex(s,png_rgb(64,64,lambda x,y:(215+((x^y)&31),135+((x+2*y)&63),96+((2*x+y)&63))))
for m in (rock,teal,fl,red):
 t=s.d['materials'][m];t['normalTexture']={'index':normal,'scale':.55};t['pbrMetallicRoughness']['baseColorTexture']={'index':base};t['pbrMetallicRoughness']['metallicRoughnessTexture']={'index':orm};t['occlusionTexture']={'index':orm,'strength':.55}
rings=[surface(s,'Lattice ring '+str(m),m,.207,.036,48,24) for m in (rock,teal,red)]
for m in rings:add_uv(s,m,[(i/48,j/24) for i in range(49) for j in range(25)])
back=cube(s,'Backdrop',fl);add_uv(s,back,[(0,0),(1,0),(1,1),(0,1)]*6);s.node('Backdrop',back,(0,0,-1.0),scale=(11,17,.12));
for i in range(12):
 for j in range(22):
  x=(i-5.5)*.45;y=(j-10.5)*.44;z=.14*cos(i*.6+j*.4);idx=s.node(f'Cell {i}-{j}',rings[(i+j*2)%3],(x,y,z),rotation=quat((1,0,0), pi*.45 + .17*sin(j*.55)),scale=(1,1,1));
  if (i+j*2)%5==0:s.anim(idx,'rotation',[quat((1,0,0),pi*.45+.15*sin(j*.55 + k*pi/8)) for k in range(17)],length=2.)
p=[(.55*sin(j*pi*.12),.12*cos(j*pi*.1),12.15-.050*j) for j in range(16)];look=(0,0,0);n=s.node('Camera',cam=0,translation=p[0],rotation=camera(p[0],look));s.anim(n,'translation',p,length=2.);s.anim(n,'rotation',[camera(x,look) for x in p],length=2.);s.write('lattice-array');
lights('lattice-array',[
 ('Amber key',(3.3,4.1,-.45),(0,0,0),172,(1,.56,.12),2.4,2.0),('Warm edge',(-3.0,-4.0,-.20),(0,0,0),110,(1,.36,.10),1.2,2.1),
 ('Soft front',(-3.5,3.2,4.4),(0,0,0),420,(.66,.88,1),3.1,2.4),('Teal edge',(4.0,-2,2.0),(0,0,0),210,(.10,.74,1),1.5,2.2),
 ('Low fill',(0,-4.3,3.0),(0,0,0),180,(.70,.90,1),2,2),('Upper fill',(0,4.0,2.1),(0,0,0),175,(1,.84,.57),1.8,2.4),
 ('Left card',(-4,-.5,1.5),(0,0,0),110,(.33,.79,.60),2.6,1.2),('Right card',(4.1,.9,1.5),(0,0,0),140,(.79,.34,.49),1.8,1.5)])
