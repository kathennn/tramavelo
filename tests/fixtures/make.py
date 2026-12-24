'''Build an original, self-contained tiny GLB with one skinned test triangle.'''
import json
from pathlib import Path
import struct

blob=bytearray(); views=[]; access=[]
def data(seq,fmt,type_,count,**kw):
    while len(blob)%4:blob.append(0)
    offset=len(blob);blob.extend(struct.pack('<'+str(len(seq))+fmt,*seq))
    j=len(views);views.append(dict(buffer=0,byteOffset=offset,byteLength=len(blob)-offset))
    a=len(access);access.append(dict(bufferView=j,componentType={'f':5126,'H':5123,'B':5121}[fmt],count=count,type=type_,**kw))
    return a
p=data([-.5,-.4,0,.5,-.4,0,0,.5,0],'f','VEC3',3,min=[-.5,-.4,0],max=[.5,.5,0]);n=data([0,0,1]*3,'f','VEC3',3)
i=data([0,1,2],'H','SCALAR',3); j=data([0,0,0,0]*3,'B','VEC4',3); w=data([1,0,0,0]*3,'f','VEC4',3)
mat=data([float(k%5==0) for k in range(16)],'f','MAT4',1)
t=data([0,1],'f','SCALAR',2,min=[0],max=[1]);x=data([0,0,0,.4,0,0],'f','VEC3',2)
while len(blob)%4:blob.append(0)
obj=dict(asset=dict(version='2.0',generator='AXIOM audit fixture, original triangle'),scene=0,scenes=[dict(nodes=[0,1,2])],
         nodes=[dict(name='Triangle',mesh=0,skin=0),dict(name='Joint'),dict(name='TestCamera',camera=0,translation=[0,0,2.3])],
         skins=[dict(joints=[1],inverseBindMatrices=mat)],cameras=[dict(type='perspective',perspective=dict(yfov=.95,aspectRatio=1,znear=.1,zfar=10))],
         meshes=[dict(primitives=[dict(attributes=dict(POSITION=p,NORMAL=n,JOINTS_0=j,WEIGHTS_0=w),indices=i,material=0)])],
         materials=[dict(pbrMetallicRoughness=dict(baseColorFactor=[.15,.72,.65,1],metallicFactor=0,roughnessFactor=.8))],
         animations=[dict(name='Slide',samplers=[dict(input=t,output=x,interpolation='LINEAR')],channels=[dict(sampler=0,target=dict(node=1,path='translation'))])],
         buffers=[dict(byteLength=len(blob))],bufferViews=views,accessors=access)
j=json.dumps(obj,separators=(',',':')).encode();j+=b' '*((-len(j))%4)
out=struct.pack('<4sII',b'glTF',2,28+len(j)+len(blob))+struct.pack('<I4s',len(j),b'JSON')+j+struct.pack('<I4s',len(blob),b'BIN\0')+blob
Path(__file__).with_name('triangle.glb').write_bytes(out)
