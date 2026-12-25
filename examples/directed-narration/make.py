#!/usr/bin/env python3
"""Build a synthetic Spanish portrait edit with original local sound effects."""
import argparse
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import wave

RATE = 48_000
FPS = 25
FRAME = RATE // FPS
VOICE_AT = 20 * FRAME


def write_wav(path, seconds, signal):
    with wave.open(str(path), 'wb') as out:
        out.setparams((1, 2, RATE, 0, 'NONE', 'not compressed'))
        out.writeframes(b''.join(struct.pack('<h', round(32767*signal(i/RATE, seconds)))
                                 for i in range(round(seconds*RATE))))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--tramavelo', default='tramavelo')
    args = parser.parse_args()
    exe = shutil.which(args.tramavelo)
    if not exe:
        parser.error('cannot find Tramavelo; use --tramavelo')
    exe = str(Path(exe).resolve())
    out = args.output.resolve()
    out.mkdir()
    src = Path(__file__).resolve().parent
    fonts = {'bold': 'NotoSansMono-Bold.ttf', 'book': 'NotoSansMono-Regular.ttf'}
    for font in fonts.values():
        shutil.copyfile(src.parent/'motion'/font, out/font)
    shutil.copyfile(src/'direction.json', out/'direction.json')

    def write(name, obj):
        (out/name).write_text(json.dumps(obj, indent=2, ensure_ascii=False)+'\n', encoding='utf-8')

    def cli(*command):
        p = subprocess.run([exe, *command], cwd=out, check=True, stdout=subprocess.PIPE)
        return json.loads(p.stdout) if '--format' in command else p.stdout

    direction = json.loads((out/'direction.json').read_text(encoding='utf-8'))
    marks = cli('voices','render','direction.json','--output','take.wav','--format','json')
    write('take-marks.json', marks)
    (out/'script.txt').write_text(''.join(x['text']+'\n' for x in direction['segments']),encoding='utf-8')
    cli('captions','align','script.txt','--audio','take.wav','--marks','take-marks.json',
        '--phrase-only','--offset-ms',str(VOICE_AT*1000//RATE),'--output','caption-cues.json')
    second = marks['segments'][1]
    reveal_frame = (VOICE_AT + (second['start_sample']+second['end_sample'])//2)//FRAME
    quiet_frame = (VOICE_AT+marks['samples']+FRAME-1)//FRAME + 8
    frames = quiet_frame+17
    samples = frames*FRAME
    write('music.json',{'schema':1,'seed':199,'tempo_bpm':96,'length_samples':samples,'intensity':27})
    cli('audio','music','music.json','--output','bed.wav')

    effects = out/'sounds'
    effects.mkdir()
    sin = lambda f,t: math.sin(math.tau*f*t)
    envelope = lambda t,d: min(1.,t/0.003,(d-t)/0.012)**2
    signals = [
        ('click',0.055,lambda t,d: 0.32*envelope(t,d)*math.exp(-52*t)*(sin(1420,t)+0.36*sin(2080,t))),
        ('alert',0.128,lambda t,d: 0.40*envelope(t,d)*(sin(635,t)+0.18*sin(1270,t))),
        ('radio',0.165,lambda t,d: 0.25*envelope(t,d)*(0.68+0.32*sin(21,t))*(sin(440,t)+sin(1390,t)*0.31)),
    ]
    for cue,dur,sig in signals:
        write_wav(effects/f'{cue}.wav',dur,sig)
    write('library.json',{'schema':1,'sounds':[{'id':cue,'path':f'sounds/{cue}.wav'} for cue,_,_ in signals]})
    write('mix.json',{'schema':1,'length_samples':samples,'tracks':[
        {'path':'take.wav','role':'speech','at':VOICE_AT},
        {'path':'bed.wav','role':'music','gain_db':-11}],
        'duck':{'threshold_dbfs':-38,'amount_db':10,'attack_ms':14,'release_ms':140},
        'effects_duck':{'threshold_dbfs':-38,'amount_db':14,'attack_ms':5,'release_ms':100},
        'sound_cues':{'library':'library.json','events':[
            {'id':'signal-lock','frame':reveal_frame,'fps':FPS},
            {'id':'radio-clear','frame':quiet_frame,'fps':FPS}],
            'placements':[{'cue':'click','at':8*FRAME,'gain_db':-10},
                          {'cue':'alert','event':'signal-lock','gain_db':-16},
                          {'cue':'radio','event':'radio-clear','gain_db':-9}]},
        'target':{'integrated_lufs':-18,'true_peak_dbtp':-1}})
    for stem in ('speech','effects','music'):
        write(f'{stem}-report.json',cli('audio','mix','mix.json','--stem',stem,'--output',f'{stem}.wav','--format','json'))
    write('mix-report.json',cli('audio','mix','mix.json','--output','mix.wav','--format','json'))

    ink=[228,245,242,255]

    def rect(x,y,w,h,color):
        return {'content':{'kind':'shape','shape':{'kind':'rect','x':x,'y':y,'w':w,'h':h},'fill':{'kind':'solid','color':color}}}

    def label(text,x,y,size,color):
        return {'transform':{'x':x,'y':y},'content':{'kind':'text','text':text,'style':{'font':'bold','size':size,'color':color}}}

    for num,name,tint,status in [(1,'scan',[113,226,235,255],'BUSCANDO SEÑAL'),(2,'lock',[255,204,120,255],'SEÑAL FIJADA'),(3,'clear',[129,236,188,255],'RADIO LIBRE')]:
        layers=[rect(24,41,6,12,tint),label('TRAMAVELO  /  AUDIO LOCAL',39,37,13,ink),
                rect(27,210,306,228,[22,36,59,255]),rect(27,210,306,3,tint),
                label(f'0{num}',46,264,43,tint),label(status,46,302,23,ink),
                label('BANCO DE PRUEBAS',47,396,12,[173,190,207,255]),
                rect(27,528,306,2,[44,65,83,255]),label('VOZ   /   EFECTOS   /   MÚSICA',29,546,13,ink),
                label('25 FPS  /  48 kHz',29,579,11,tint)]
        for i,level in enumerate([0.10,0.29,0.15,0.47,0.68,0.28,0.83,0.42,0.31,0.62,0.51,0.23,0.13]):
            h=round((level*(0.6+num/5))*36)
            layers.append(rect(48+i*15,377-h,6,h,tint))
        write(f'{name}.json',{'schema':1,'width':360,'height':640,'fps':FPS,'frames':1,
              'background':[10,21,36,255],'fonts':fonts,'layers':layers})
        cli('motion',f'{name}.json','--output',name)
    write('portrait.json',{'schema':1,'width':360,'height':640,'fps':FPS,'audio':'mix.wav','fonts':fonts,
          'sources':{s:{'kind':'still','path':f'{s}/frame-000000.png'} for s in ['scan','lock','clear']},
          'clips':[{'source':'scan','count':reveal_frame},{'source':'lock','count':quiet_frame-reveal_frame},{'source':'clear','count':frames-quiet_frame}],
          'captions':{'x':0,'y':0,'track':{'style':{'font':'book','size':22,'align':'center','color':ink},'pad':4,
                      'portrait':{'top_percent':16,'margins_percent':[7,7],'active_style':{'font':'bold','size':24,'color':ink},'backing':[15,27,46,255]},
                      'file':'caption-cues.json'}}})
    state=cli('timeline','inspect','portrait.json','--format','json')
    assert state['clips'][1]['timeline_start']*FRAME==reveal_frame*FRAME and state['frames']*FRAME==samples
    cli('timeline','preview','portrait.json','--frame',str(reveal_frame),'--output','signal-lock.png')
    cli('timeline','preview','portrait.json','--frame',str(quiet_frame),'--output','radio-clear.png')
    write('timeline-report.json',state)
    print(f'{samples} samples; {frames} frames. Reveal {reveal_frame}, radio clear {quiet_frame}.')


if __name__ == '__main__':
    main()
