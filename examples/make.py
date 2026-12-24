"""Generate the two original Tramavelo demo scenes using only Python stdlib."""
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

s=Scene();night=s.mat('Set / midnight',(0.016,0.031,0.054),0.12,0.49);copper=s.mat('Satin copper',(0.77,0.32,0.083),0.77,0.33);blue=s.mat('Porcelain cobalt',(0.018,0.18,0.38),0.19,0.29,(0.006,0.021,0.043));mint=s.mat('Indicator',(0.05,0.64,0.48),0.28,0.42,(0.008,0.17,0.13))
floor=cube(s,'Midnight stage',night);ring=surface(s,'Copper ring',copper,1.35,0.055);node=surface(s,'Mint marker',mint,0.11,None,24,12);core=surface(s,'Cobalt core',blue,0.60)
s.node('Cyclorama ground',floor,(0,-1.58,0),scale=(200,0.1,200));s.node('Core',core,(0,0.15,0));s.node('Socket upper',floor,(0,-1.38,0),scale=(3.2,0.29,2.65));s.node('Socket stripe',cube(s,'Indicator beam',mint),(0,-1.37,1.34),scale=(1.55,0.012,0.018))
for q,axis in enumerate(([1,0,0],[0,0,1],[1,0,1])):
 pivot=s.node(f'Pivot {q+1}',translation=(0,0.15,0));g=s.node(f'Orbital ring {q+1}',ring,rotation=quat([0,1,0],q*pi/4),scale=(1+0.13*q,)*3,parent=pivot)
 s.node(f'Signal {q+1}',node,(1.35,0,0),parent=g);s.anim(pivot,'rotation',[quat(axis,0.48+q*0.36+j*(0.29+0.02*q)) for j in range(13)])
p=[(0.90+0.29*sin(j*pi/10),1.00+0.14*cos(j*pi/10),6.78-0.07*j) for j in range(11)];focus=(0,-0.10,0);c=s.node('Camera',cam=0,translation=p[0],rotation=camera(p[0],focus));s.anim(c,'translation',p);s.anim(c,'rotation',[camera(x,focus) for x in p]);s.write('orbital-relay')
lights('orbital-relay',[('Copper key',(3.2,3.8,3.1),(0,0,0),850,(1,0.63,0.34),3.1,2.1),('Aqua edge',(-3.2,1.7,-1.9),(0,0,0),650,(0.22,0.78,1),2.6,2.6),('Soft blue front',(-2.3,1.2,4.1),(0,0,0),260,(0.48,0.68,1),2.5,2.0)])

s=Scene();stone=s.mat('Slate',(0.023,0.044,0.061),0.26,0.60);gold=s.mat('Aged gold',(0.84,0.36,0.069),0.52,0.33);rose=s.mat('Rose glass enamel',(0.56,0.07,0.13),0.25,0.37,(0.029,0.005,0.009));teal=s.mat('Turquoise rim',(0.063,0.56,0.62),0.44,0.43,(0.011,0.051,0.069))
block=cube(s,'Slate block',stone);blades=[cube(s,'Gold shutter',gold),cube(s,'Rose shutter',rose),cube(s,'Aqua shutter',teal)];strip=cube(s,'Aqua guide',teal)
s.node('Ground',block,(0,-1.65,0),scale=(190,0.1,190));s.node('Rear left',block,(-8,3,-7.0),scale=(10,12,0.2));s.node('Rear right',block,(7,3,-7.4),scale=(10,12,0.2));
for i in range(7):
 x=(i-3)*0.63; z=-0.18*(i-3);h=0.25+0.12*i
 s.node(f'Slate riser {i+1}',block,(x,-1.60+h/2,z),scale=(0.59,h,1.92));s.node(f'Riser edge {i+1}',strip,(x,-1.57+h,z+0.97),scale=(0.58,0.024,0.014));
 pivot=s.node(f'Hinge {i+1}',translation=(x,-1.58+h,z));s.node(f'Prism {i+1}',blades[i%3],translation=(0,0.79,0),rotation=quat([0,0,1],-0.085+0.025*i),scale=(0.36,1.56+0.095*i,0.23),parent=pivot)
 s.anim(pivot,'rotation',[quat([0,1,0],0.2+0.83*sin(j*pi/12-i*0.32)) for j in range(25)])
p=[(2.1-0.36*j,1.02+0.18*sin(j*pi/10),6.35+0.14*j) for j in range(11)];focus=(0,-0.34,0);c=s.node('Camera',cam=0,translation=p[0],rotation=camera(p[0],focus));s.anim(c,'translation',p);s.anim(c,'rotation',[camera(x,focus) for x in p]);s.write('prism-steps')
lights('prism-steps',[('Apricot key',(3,3,3),(0,-0.4,0),700,(1,0.57,0.31),2.7,1.6),('Aqua sweep',(-3,1.1,0.5),(0,-0.35,0),610,(0.13,0.72,1),1.3,3.0),('Pink backlight',(1.2,1.3,-3.0),(0,-0.5,0),570,(1,0.16,0.30),1.5,2.2),('Cool sky',(0,5.7,1),(0,-1,0),390,(0.36,0.58,1),6,5)])
