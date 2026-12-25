#!/usr/bin/env python3
"""Build original modular character, hand, prop, set and two shot projects."""
import argparse
from math import cos, sin, tau
import json
from pathlib import Path
import struct
import subprocess


def text(path,obj):
    path.write_text(json.dumps(obj,indent=2,ensure_ascii=False)+'\n',encoding='utf-8')


def primitive(name,shape,material,center,scale):
    return dict(id=name,primitive=dict(shape=shape,material=material,**({} if shape=='box' else {'segments':16})),translation=center,scale=scale)


def build(binary,out,name,materials,roots,stage=False):
    source=out/'assets'/f'{name}.json'
    path=out/'assets'/f'{name}.glb'
    # Procedural scene build always requires an authoring camera. It is last and
    # removed from reusable components; the set supplies both real shot cameras.
    helper={'id':'asset_preview','translation':[0,2,4],'camera':{'look_at':[0,1,0]}}
    text(source,dict(schema=1,materials=materials,nodes=roots if stage else roots+[helper]))
    subprocess.run([binary,'scene','build',str(source),'--output',str(path)],check=True)
    raw=path.read_bytes();n,=struct.unpack_from('<I',raw,12)
    doc=json.loads(raw[20:20+n]); data=bytearray(raw[28+n:])
    if not stage:
        assert doc['nodes'][-1]['name']=='asset_preview'
        doc['nodes'].pop();doc['scenes'][0]['nodes'].pop();del doc['cameras']
    return path,doc,data


def write_glb(path,doc,data):
    while len(data)%4: data.append(0)
    doc['buffers'][0]['byteLength']=len(data)
    js=json.dumps(doc,separators=(',',':')).encode();js+=b' '*((-len(js))%4)
    path.write_bytes(struct.pack('<4sII',b'glTF',2,28+len(js)+len(data))+struct.pack('<I4s',len(js),b'JSON')+js+
                     struct.pack('<I4s',len(data),b'BIN\x00')+data)


def sleeve(doc,data):
    """Original tube skin with two weighted joints and explicit inverse binds."""
    nodes=doc['nodes']; shoulder,elbow=(next(i for i,n in enumerate(nodes) if n['name']==name)
                                        for name in ('torso/upper','torso/upper/elbow'))
    def add(ty,fmt,rows,bounds=False):
        while len(data)%4:data.append(0)
        blob=struct.pack('<'+fmt*sum(len(row) for row in rows),*[x for row in rows for x in row])
        view=len(doc['bufferViews']);doc['bufferViews'].append(dict(buffer=0,byteOffset=len(data),byteLength=len(blob)))
        data.extend(blob);i=len(doc['accessors']);acc=dict(bufferView=view,count=len(rows),type=ty,componentType={'f':5126,'H':5123}[fmt]);doc['accessors'].append(acc)
        if bounds:acc.update(min=[min(x) for x in zip(*rows)],max=[max(x) for x in zip(*rows)])
        return i
    pos=[];norm=[];joints=[];weights=[];indices=[];segs=12
    # World positions and bind matrices agree at the initial authoring pose.
    for ring,(z,rad,upper) in enumerate(((.03,.105,1.),(.21,.105,.85),(.32,.098,.5),(.46,.088,.12),(.62,.078,0.))):
        for side in range(segs):
            c,s=cos(side*tau/segs),sin(side*tau/segs)
            pos.append((.44+rad*c,1.33+rad*s,z));norm.append((c,s,0.));joints.append((0,1,0,0));weights.append((upper,1.-upper,0.,0.))
            if ring:
                a=(ring-1)*segs+side;b=(ring-1)*segs+(side+1)%segs;c1=a+segs;d=b+segs
                indices.extend(((a,b,c1),(b,d,c1)))
    def inv(x,y,z):return (1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.,-x,-y,-z,1.)
    bind=add('MAT4','f',[inv(.44,1.33,0),inv(.44,1.33,.32)])
    doc['skins']=[dict(joints=[shoulder,elbow],skeleton=shoulder,inverseBindMatrices=bind)]
    m=len(doc['meshes']);material=next(i for i,x in enumerate(doc['materials']) if x['name']=='suit')
    doc['meshes'].append(dict(primitives=[dict(attributes=dict(POSITION=add('VEC3','f',pos,True),NORMAL=add('VEC3','f',norm),
                    JOINTS_0=add('VEC4','H',joints),WEIGHTS_0=add('VEC4','f',weights)),indices=add('SCALAR','H',indices),material=material)]))
    doc['scenes'][0]['nodes'].append(len(nodes));nodes.append(dict(name='sleeve',mesh=m,skin=0))


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('binary',type=Path);p.add_argument('output',type=Path);a=p.parse_args()
    binary=str(a.binary.resolve(strict=True));out=a.output.resolve();out.mkdir();(out/'assets').mkdir()
    def mat(rgb):return dict(base_color=rgb,emissive=[x*.13 for x in rgb],roughness=.72)
    suit=mat([.035,.42,.48]);seam=mat([.09,.16,.24]);glass=mat([.40,.84,.90]);gold=mat([.94,.66,.20]);ink=mat([.04,.08,.12]);white=mat([.55,.66,.74])
    limbs=[primitive('boot_left','box','seam',[-.16,.18,.05],[.23,.36,.31]),primitive('boot_right','box','seam',[.16,.18,.05],[.23,.36,.31]),
           primitive('leg_l','cylinder','suit',[-.16,.48,0],[.19,.54,.18]),primitive('leg_r','cylinder','suit',[.16,.48,0],[.19,.54,.18]),
           primitive('body','box','suit',[0,1.03,0],[.63,.67,.38]),primitive('badge','box','gold',[0,1.12,.198],[.17,.12,.042]),
           primitive('helmet','sphere','seam',[0,1.63,0],[.44,.46,.40]),primitive('visor','box','glass',[0,1.65,.157],[.32,.14,.104]),
           primitive('rest_arm','cylinder','suit',[-.40,1.03,.02],[.15,.47,.16]),
           dict(id='upper',translation=[.44,1.33,0],children=[primitive('upper_strut','box','trim',[0,0,.17],[.14,.14,.36]),dict(id='elbow',translation=[0,0,.32],children=[primitive('forearm_strut','box','trim',[0,0,.16],[.13,.13,.36]),dict(id='wrist',translation=[0,0,.32])])])]
    path,doc,data=build(binary,out,'navigator',dict(suit=suit,seam=seam,glass=glass,gold=gold,trim=mat([.105,.65,.65])),[dict(id='torso',children=limbs)])
    sleeve(doc,data);write_glb(path,doc,data)
    fingers=[primitive(f'finger_{i}','box','seam',[x,0,.071],[.031,.055,.11]) for i,x in enumerate((-.05,-.016,.018,.05))]
    path,doc,data=build(binary,out,'glove',dict(suit=suit,seam=seam),[
         primitive('cuff','cylinder','suit',[0,0,0],[.15,.12,.143]),primitive('palm','box','seam',[0,0,.10],[.18,.115,.21]),
         dict(id='curl',translation=[0,.020,.19],children=fingers),dict(id='grip',translation=[0,.065,.204])]);write_glb(path,doc,data)
    path,doc,data=build(binary,out,'prism',dict(gold=gold,glass=glass,ink=ink),[
         primitive('case','box','gold',[0,.055,0],[.19,.11,.20]),primitive('stripe','box','ink',[0,.075,.103],[.14,.038,.015]),
         primitive('core','sphere','glass',[0,.121,0],[.11,.11,.11])]);write_glb(path,doc,data)
    path,doc,data=build(binary,out,'station',dict(ink=ink,white=white,suit=suit,gold=gold),[
         primitive('floor','box','ink',[0,-.12,.4],[7,.23,7]),primitive('station','box','suit',[1.3,.45,.72],[.63,.9,.63]),
         primitive('dock','box','white',[.44,1.12,1.02],[.37,.20,.42]),primitive('rear','box','gold',[-1.36,.16,-.28],[.27,.31,.62]),
         dict(id='wide',translation=[-2.75,2.3,4.9],camera=dict(look_at=[.24,.99,.33],vertical_fov_deg=38)),
         dict(id='pov',translation=[.23,1.76,.11],camera=dict(look_at=[.44,1.48,.97],vertical_fov_deg=57)),
         dict(id='key',rotation_deg=[-33,-42,0],light=dict(kind='directional',intensity=2.8,color=[1,.95,.86])),
         dict(id='fill',translation=[-2.,3.,3.6],light=dict(kind='point',intensity=55,color=[.70,.85,1.])),
         dict(id='rim',translation=[.5,1.8,-1.3],light=dict(kind='point',intensity=18,color=[.45,.77,1.])),
         ],True);write_glb(path,doc,data)

    def gesture(slot,anchor,values,property_name='rotation_deg'):
        return dict(slot=slot,anchor=anchor,property=property_name,keys=[dict(time=t,value=v) for t,v in values])
    arm=lambda pts:gesture('actor','shoulder',[(t,[v,0,0]) for t,v in pts]);elbow=lambda pts:gesture('actor','elbow',[(t,[v,0,0]) for t,v in pts]);curl=lambda pts:gesture('hand','curl',[(t,[v,0,0]) for t,v in pts]);prop=lambda pts:gesture('prop','root',[(t,[0,y,z]) for t,y,z in pts],'translation')
    reach=[arm([(0,20),(1,0)]),elbow([(0,9),(1,0)]),curl([(0,0),(1,0)]),prop([(0,-.04,.08),(1,0,0)])]
    interaction=[arm([(0,-6),(.5,7),(1,7),(1.5,-8),(2.5,-8),(3,0),(4,0)]),
                 elbow([(0,4),(.5,7),(1,7),(1.5,-13),(2.5,-13),(3,0),(4,0)]),
                 curl([(0,0),(.5,0),(1,55),(3,55),(3.55,0),(4,0)]),
                 prop([(0,-.21,.11),(.5,0,0),(3.35,0,0),(3.85,-.17,.15),(4,-.17,.15)])]
    grasp=[arm([(0,0),(1,0),(2,0)]),curl([(0,0),(.5,55),(1.25,55),(2,0)]),prop([(0,0,0),(1.25,0,0),(2,-.17,.15)])]
    show=[arm([(0,0),(.8,-8),(1.4,-8),(2,0)]),elbow([(0,0),(.8,-13),(1.4,-13),(2,0)]),curl([(0,55),(2,55)])]
    catalog=dict(schema=1,assets=dict(navigator=dict(kind='character',path='assets/navigator.glb',anchors=dict(shoulder='torso/upper',elbow='torso/upper/elbow',wrist='torso/upper/elbow/wrist')),
        glove=dict(kind='hand',path='assets/glove.glb',anchors=dict(curl='curl',grip='grip')),prism=dict(kind='prop',path='assets/prism.glb'),station=dict(kind='set',path='assets/station.glb')),
        gestures=dict(rest_pose=[arm([(0,10)]),elbow([(0,8)]),curl([(0,0)])],reach=reach,grasp_release=grasp,show_to_camera=show,interaction=interaction))
    text(out/'catalog.json',catalog)
    instances=[dict(id='stage',asset='station'),dict(id='keeper',asset='navigator'),dict(id='hand',asset='glove',attach=dict(instance='keeper',anchor='wrist')),
                dict(id='sample',asset='prism',attach=dict(instance='hand',anchor='grip'))]
    def shot(extra):
        return dict(schema=1,instances=instances+extra,clips={name:dict(gesture=name,bind={s:{'actor':'keeper','hand':'hand','prop':'sample'}[s] for s in sorted({t['slot'] for t in tracks})}) for name,tracks in catalog['gestures'].items()})
    text(out/'wide.json',shot([dict(id='spare',asset='prism',translation=[1.29,.9,.72])]))
    text(out/'pov.json',shot([]))
    for name in ('wide','pov'):
        subprocess.run([binary,'scene','shot','build',str(out/f'{name}.json'),'--catalog',str(out/'catalog.json'),'--output',str(out/f'{name}.glb')],check=True)


if __name__=='__main__':main()
