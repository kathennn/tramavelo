"""Reproduce the Mitsuba comparison on the original Orbital Relay GLB.

Dependencies: Python, Mitsuba 3.10, a compatible system libLLVM (18+), NumPy,
Pillow and PyOpenColorIO. This optional script is not a renderer dependency.
The converter intentionally supports this example's embedded, dense, rigid GLB.
"""
from pathlib import Path
from argparse import ArgumentParser
import json
import struct
import time
import math
import numpy as np
from PIL import Image
import PyOpenColorIO as ocio
import mitsuba as mi
import drjit as dr


def unit(v):
    v=np.asarray(v,dtype=np.float64);return v/np.linalg.norm(v)


def slerp(a,b,f):
    a=unit(a);b=unit(b);dot=np.dot(a,b)
    if dot<0: b=-b;dot=-dot
    if dot>.9995:return unit(a+(b-a)*f)
    angle=math.acos(float(np.clip(dot,-1,1)))
    return (a*math.sin(angle*(1-f))+b*math.sin(angle*f))/math.sin(angle)


def matrix(t,q,s):
    x,y,z,w=unit(q);m=np.eye(4)
    m[:3,:3]=np.array([[1-2*(y*y+z*z),2*(x*y-z*w),2*(x*z+y*w)],
                      [2*(x*y+z*w),1-2*(x*x+z*z),2*(y*z-x*w)],
                      [2*(x*z-y*w),2*(y*z+x*w),1-2*(x*x+y*y)]])*np.asarray(s)[None,:]
    m[:3,3]=t;return m


class Demo:
    def __init__(self,path,dst):
        raw=path.read_bytes();n=struct.unpack_from('<I',raw,12)[0]
        self.doc=json.loads(raw[20:20+n]);self.bin=raw[28+n:];self.meshes=[]
        for i,g in enumerate(self.doc['meshes']):
            assert len(g['primitives'])==1
            p=g['primitives'][0]; vert=self.arr(p['attributes']['POSITION']);norm=self.arr(p['attributes']['NORMAL']);ids=self.arr(p['indices']).reshape(-1,3)
            ply=(dst/f'demo_mesh_{i}.ply').resolve()
            with ply.open('wb') as f:
                f.write((f'ply\nformat binary_little_endian 1.0\nelement vertex {len(vert)}\nproperty float x\nproperty float y\nproperty float z\nproperty float nx\nproperty float ny\nproperty float nz\nelement face {len(ids)}\nproperty list uchar uint vertex_indices\nend_header\n').encode())
                f.write(np.c_[vert,norm].astype('<f4').tobytes())
                tri=np.zeros(len(ids),dtype=[('n','u1'),('indices','<u4',(3,))]);tri['n']=3;tri['indices']=ids;f.write(tri.tobytes())
            self.meshes.append((ply,self.doc['materials'][p['material']]))

    def arr(self,i):
        a=self.doc['accessors'][i];v=self.doc['bufferViews'][a['bufferView']]; assert not v.get('byteStride')
        n={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4}[a['type']]
        dt={5123:'<u2',5125:'<u4',5126:'<f4'}[a['componentType']]
        return np.frombuffer(self.bin,dtype=dt,count=a['count']*n,offset=v.get('byteOffset',0)+a.get('byteOffset',0)).reshape(a['count'],n)

    def pose(self,t):
        nodes=[{'translation':n.get('translation',[0,0,0]),'rotation':n.get('rotation',[0,0,0,1]),'scale':n.get('scale',[1,1,1])} for n in self.doc['nodes']]
        animation=self.doc['animations'][0]
        for c in animation['channels']:
            sampler=animation['samplers'][c['sampler']]; times=self.arr(sampler['input']).flatten(); data=self.arr(sampler['output'])
            j=int(np.searchsorted(times,t,side='right')); target=c['target']; path=target['path']
            if j==0: value=data[0]
            elif j>=len(times): value=data[-1]
            else:
                f=(t-times[j-1])/(times[j]-times[j-1]);value=slerp(data[j-1],data[j],f) if path=='rotation' else (1-f)*data[j-1]+f*data[j]
            nodes[target['node']][path]=value
        posed={}
        def visit(i,parent):
            x=nodes[i];m=parent@matrix(x['translation'],x['rotation'],x['scale']);posed[i]=m
            for j in self.doc['nodes'][i].get('children',[]):visit(j,m)
        for i in self.doc['scenes'][self.doc['scene']]['nodes']:visit(i,np.eye(4))
        return posed


def rgb(a):return {'type':'rgb','value':list(a)}


def scene_dict(model,t,specs,spp):
    posed=model.pose(t); cam=None
    out=dict(type='scene',integrator={'type':'path','max_depth':7,'rr_depth':5})
    for i,m in posed.items():
        node=model.doc['nodes'][i]
        if 'camera' in node:
            cam=m; yfov=model.doc['cameras'][node['camera']]['perspective']['yfov']
            out['sensor']={'type':'perspective','fov':math.degrees(yfov),'fov_axis':'y','near_clip':.12,'far_clip':65,
                           'to_world':mi.ScalarTransform4f().look_at(origin=cam[:3,3],target=cam[:3,3]-cam[:3,2],up=cam[:3,1]),
                           'sampler':{'type':'independent','sample_count':spp},
                           'film':{'type':'hdrfilm','width':768,'height':432,'pixel_format':'rgb','component_format':'float32','rfilter':{'type':'box'}}}
        if 'mesh' not in node:continue
        file,mat=model.meshes[node['mesh']];p=mat['pbrMetallicRoughness']
        o=dict(type='ply',filename=str(file),to_world=mi.ScalarTransform4f(m),bsdf={'type':'principled','base_color':rgb(p['baseColorFactor'][:3]),'roughness':p['roughnessFactor'],'metallic':p['metallicFactor']})
        if mat.get('emissiveFactor'):o['emitter']={'type':'area','radiance':rgb(mat['emissiveFactor'])}
        out[f'obj{i}']=o
    out['world']={'type':'constant','radiance':rgb([.035*.5,.048*.5,.070*.5])}
    for i,spec in enumerate(specs):
        axis=unit(spec['direction_gltf']);right=unit(np.cross(axis,[0,0,1] if abs(axis[1])>.98 else [0,1,0]));up=unit(np.cross(right,axis))
        w,h=spec['size_m'],spec['size_y_m'];m=np.eye(4);m[:3,0]=right*w/2;m[:3,1]=up*h/2;m[:3,2]=axis;m[:3,3]=spec['position_m_gltf']
        # Lambertian watts-to-radiance translation for this comparison, not a
        # claim that Blender or Tramavelo use the same RGB lighting units.
        rad=np.asarray(spec['linear_rgb'])*spec['power_w_blender']/(math.pi*w*h)
        out[f'light{i}']={'type':'rectangle','to_world':mi.ScalarTransform4f(m),'emitter':{'type':'area','radiance':rgb(rad)}}
    return out,cam[:3,3].tolist()


def ocio_processor(path):
    c=ocio.Config.CreateFromFile(str(path))
    view=ocio.DisplayViewTransform(src=c.getColorSpace('scene_linear').getName(),display='sRGB',view='AgX')
    p=ocio.LegacyViewingPipeline();p.setDisplayViewTransform(view);p.setLooksOverride('AgX - Medium High Contrast');p.setLooksOverrideEnabled(True)
    return p.getProcessor(c,c.getCurrentContext()).getDefaultCPUProcessor()


def main():
    p=ArgumentParser();p.add_argument('--scene',type=Path,required=True);p.add_argument('--lights',type=Path,required=True);p.add_argument('--ocio',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
    p.add_argument('--variant',default='llvm_ad_rgb');p.add_argument('--threads',type=int,default=2);p.add_argument('--samples',type=int,default=16);p.add_argument('--frames',default='0,12,24,36,48,60,72,84,95');a=p.parse_args()
    begin=time.perf_counter();mi.set_variant(a.variant);dr.set_thread_count(a.threads);a.out.mkdir(parents=True,exist_ok=True)
    assets=a.out/'mesh_cache';assets.mkdir(exist_ok=True);model=Demo(a.scene,assets);spec=json.loads(a.lights.read_text())['formats'][0]['area_lights_and_proxies'];view=ocio_processor(a.ocio)
    setup=time.perf_counter()-begin; ids=[int(x) for x in a.frames.split(',')]
    def run(f,label):
        start=time.perf_counter();d,pos=scene_dict(model,f/24,spec,a.samples);scene=mi.load_dict(d)
        img=mi.render(scene,spp=a.samples,seed=43);values=np.ascontiguousarray(np.asarray(img),dtype=np.float32);view.applyRGB(values.reshape(-1,3));rgb8=np.clip(values*255+.5,0,255).astype(np.uint8)
        Image.fromarray(rgb8).save(a.out/f'{label}.png', compress_level=1)
        return dict(frame=f,elapsed_s=time.perf_counter()-start,camera_position_gltf=pos)
    warm=run(ids[0],'warmup');start=time.perf_counter();rows=[run(f,f'frame-{f:06}') for f in ids];elapsed=time.perf_counter()-start
    report={'version':mi.__version__,'variant':mi.variant(),'threads':dr.thread_count(),'samples':a.samples,'filter':'box','denoise':False,'resolution':[768,432],'fps':24,'setup_s':setup,'warmup_s':warm['elapsed_s'],'active_s':elapsed,'avg_s':elapsed/len(ids),'frames':rows}
    (a.out/'mitsuba-report.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report),flush=True)
if __name__=='__main__':main()
