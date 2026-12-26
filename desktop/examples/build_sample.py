#!/usr/bin/env python3
"""Build a short offline example with the same Rust CLI used by desktop."""
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import wave

engine = Path(sys.argv[1]).resolve()
root = Path(sys.argv[2]).resolve()
out = Path(sys.argv[3]).resolve()
W, H, FPS, FRAMES, RATE = 216, 384, 12, 48, 48_000


def write(name, value):
    (out / name).write_text(json.dumps(value, ensure_ascii=False, indent=2)+'\n', encoding='utf-8')


def cli(*args):
    subprocess.run([engine, *args], cwd=out, check=True)


out.mkdir(parents=True, exist_ok=True)
for directory in ('motion-frames', 'beacon-frames'):
    target = out / directory
    if target.is_dir():
        shutil.rmtree(target)
(out / 'beacon.glb').unlink(missing_ok=True)
shutil.copyfile(root/'examples/motion/NotoSansDisplay-Bold.ttf',out/'NotoSansDisplay-Bold.ttf')
shutil.copyfile(root/'examples/motion/OFL.txt',out/'FONT-LICENSE.txt')
shutil.copyfile(root/'examples/cinematic/stage.json',out/'beacon-stage.json')


def line(text, x, y, size, color):
    return {'transform':{'x':x,'y':y},'content':{'kind':'text','text':text,'style':{'font':'bold','size':size,'color':color}}}


def shape(x,y,w,h,color):
    return {'content':{'kind':'shape','shape':{'kind':'rect','x':x,'y':y,'w':w,'h':h},'fill':{'kind':'solid','color':color}}}


ink=[229,239,250,255]; warm=[255,195,106,255]
write('signal-2d.json',{
    'schema':1,'width':W,'height':H,'fps':FPS,'frames':12,'background':[12,24,41,255],
    'fonts':{'bold':'NotoSansDisplay-Bold.ttf'},'layers':[
        shape(17,58,165,2,warm),line('TRAMAVELO',17,42,18,ink),line('01',17,106,65,warm),
        line('BEACON',17,180,29,ink),line('LA SEÑAL',17,215,19,ink),
        shape(17,258,181,2,[81,134,170,255]),
        {'transform':{'x':17,'y':320},'content':{'kind':'progress','width':181,'height':4,'radius':2,
            'track':[52,75,98,255],'bar':warm,'from_ms':0,'to_ms':916}},
        *[shape(22+i*22,288-h,8,h,warm) for i,h in enumerate([12,26,15,36,23,29,13])],
    ]})
cli('motion','signal-2d.json','--output','motion-frames')
cli('scene','build','beacon-stage.json','--output','beacon.glb')
write('beacon-3d.json',{'schema':1,'scene':'beacon.glb','width':W,'height':H,'fps':FPS,
     'exposure_ev':0.3,'shots':[{'id':'signal','frames':24,'camera':'close','source':{'clip':'Signal','start_frame':0}}]})
cli('scene','sequence','render','beacon-3d.json','--output','beacon-frames')
with wave.open(str(out/'signal.wav'),'wb') as audio:
    audio.setparams((1,2,RATE,0,'NONE','not compressed'))
    signal=[]
    for i in range(FRAMES*RATE//FPS):
        t=i/RATE; beat=(t+.04)%0.5
        envelope=min(1.,t*20,(FRAMES/FPS-t)*20)*math.exp(-12*beat)
        signal.append(round(3500*envelope*(math.sin(2*math.pi*220*t)+.3*math.sin(2*math.pi*330*t))))
    audio.writeframes(struct.pack(f'<{len(signal)}h',*signal))
write('project.json',{'schema':1,'width':W,'height':H,'fps':FPS,
   'sources':{'motion-2d':{'kind':'png_sequence','path':'motion-frames','fps':FPS},
              'beacon-3d':{'kind':'png_sequence','path':'beacon-frames','fps':FPS}},
   'clips':[{'source':'motion-2d','count':12},{'source':'beacon-3d','count':24},{'source':'motion-2d','count':12}],
   'audio':'signal.wav','fonts':{'bold':'NotoSansDisplay-Bold.ttf'},
   'captions':{'x':W//2,'y':325,'track':{'style':{'font':'bold','size':16,'align':'center','color':[242,245,250,255]},
       'file':'captions.json'}}})
write('captions.json',[{'start_ms':1000,'end_ms':3000,'text':'SEÑAL / SIGNAL'}])
cli('timeline','inspect','project.json','--media',sys.argv[4] if len(sys.argv) > 4 else 'native','--format','json')
