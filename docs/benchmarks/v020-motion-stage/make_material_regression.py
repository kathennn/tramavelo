#!/usr/bin/env python3
"""Derive an all-synthetic sampler/material regression scene from Motion Stage Textured."""
import json
import struct
import sys
import zlib
from copy import deepcopy
from pathlib import Path

src, dst = map(Path, sys.argv[1:])
raw = src.read_bytes()
n = struct.unpack_from('<I', raw, 12)[0]
g = json.loads(raw[20:20+n])
bin_ = bytearray(raw[28+n:])
assert g['buffers'][0]['byteLength'] == len(bin_)

def chunk(kind, b):
    return struct.pack('>I',len(b)) + kind + b + struct.pack('>I',zlib.crc32(kind+b))
raster = b''.join(bytes([0])+b''.join(bytes([80+x*9,180-y*8,60,255 if (x//3+y//3)%2 else 42]) for x in range(16)) for y in range(16))
alpha = b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',16,16,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(raster))+chunk(b'IEND',b'')
g['bufferViews'].append({'buffer':0,'byteOffset':len(bin_),'byteLength':len(alpha)})
bin_.extend(alpha); bin_.extend(b'\0'*(-len(bin_)%4));g['buffers'][0]['byteLength']=len(bin_)
g['images'].append({'bufferView':len(g['bufferViews'])-1,'mimeType':'image/png','name':'Synthetic checker alpha'})
g.setdefault('samplers',[]).append({'wrapS':33648,'wrapT':33071,'magFilter':9728}); sampler=len(g['samplers'])-1
g['textures'].append({'sampler':sampler,'source':len(g['images'])-1});checker=len(g['textures'])-1
orm=g['materials'][0]['pbrMetallicRoughness']['metallicRoughnessTexture']['index'];g['textures'].append(dict(deepcopy(g['textures'][orm]),sampler=sampler));different_orm=len(g['textures'])-1
for i,m in enumerate(g['materials']):
    m['doubleSided']=True
    mat=m['pbrMetallicRoughness']; base=mat['baseColorTexture']['index']
    m['emissiveTexture']={'index':base};m['emissiveFactor']=[0.035,0.08,0.12]
    if i==0:
        m['alphaMode']='MASK';m['alphaCutoff']=0.55;mat['baseColorTexture']={'index':checker}
    else:
        mat['baseColorTexture']['extensions']={'KHR_texture_transform':{'rotation':0.37,'scale':[0.91,1.23],'offset':[-0.17,0.26]}}
    if i%2==0:m['occlusionTexture']['index']=different_orm
used=g.setdefault('extensionsUsed',[])
if 'KHR_texture_transform' not in used:used.append('KHR_texture_transform')
h=json.dumps(g,separators=(',',':'),allow_nan=False).encode();h+=b' '*(-len(h)%4)
dst.write_bytes(struct.pack('<4sIIII',b'glTF',2,28+len(h)+len(bin_),len(h),0x4E4F534A)+h+struct.pack('<II',len(bin_),0x004E4942)+bin_)
