#!/usr/bin/env python3
"""Write the original mini-scenes used by the exact RGB test. Standard library only."""

import copy
import json
import struct
import zlib
from pathlib import Path

DEST = Path(__file__).resolve().parent / 'scenes'
FORMAT = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4}


def rgba(rows):
    def chunk(tag, data):
        return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data))
    header = struct.pack('>IIBBBBB', len(rows[0]), len(rows), 8, 6, 0, 0, 0)
    scanlines = b''.join(b'\0' + b''.join(bytes(pixel) for pixel in row) for row in rows)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) + chunk(b'IDAT', zlib.compress(scanlines)) + chunk(b'IEND', b'')


class Scene:
    def __init__(self):
        self.data = bytearray()
        self.d = dict(asset={'version': '2.0', 'generator': 'Tramavelo visual regression fixtures'}, scene=0,
                      scenes=[{'nodes': [0]}], nodes=[{'camera': 0, 'name': 'GoldenCamera'}],
                      cameras=[{'type': 'perspective', 'perspective': dict(aspectRatio=1, yfov=1.1, znear=.5, zfar=6)}],
                      bufferViews=[], accessors=[], meshes=[], materials=[])

    def view(self, data, **extra):
        self.data.extend(b'\0' * (-len(self.data) % 4))
        self.d['bufferViews'].append(dict(buffer=0, byteOffset=len(self.data), byteLength=len(data), **extra))
        self.data.extend(data)
        return len(self.d['bufferViews']) - 1

    def acc(self, typ, rows, fmt='f', bounds=False):
        count, width = len(rows), FORMAT[typ]
        rows = [(x,) for x in rows] if width == 1 else rows
        v = self.view(struct.pack('<' + fmt * (width * count), *(x for row in rows for x in row)))
        a = dict(type=typ, count=count, bufferView=v, componentType={'f': 5126, 'H': 5123}[fmt])
        if bounds:
            a.update(min=[min(c) for c in zip(*rows)], max=[max(c) for c in zip(*rows)])
        self.d['accessors'].append(a)
        return len(self.d['accessors']) - 1

    def node(self, **node):
        n = len(self.d['nodes'])
        self.d['nodes'].append(node)
        self.d['scenes'][0]['nodes'].append(n)
        return n

    def mat(self, name, rgb, *, emit=False, color_tex=None, normal_tex=None, mode='OPAQUE', double=True):
        pbr = dict(baseColorFactor=[*rgb, 1], metallicFactor=0, roughnessFactor=.85)
        if color_tex is not None:
            pbr['baseColorTexture'] = {'index': color_tex}
        m = dict(name=name, pbrMetallicRoughness=pbr, doubleSided=double, alphaMode=mode)
        if mode == 'MASK':
            m['alphaCutoff'] = .5
        if normal_tex is not None:
            m['normalTexture'] = {'index': normal_tex, 'scale': 1.0}
        if emit:
            m['emissiveFactor'] = rgb
        self.d['materials'].append(m)
        return len(self.d['materials']) - 1

    def tex(self, rows, wrap_s, wrap_t, filt):
        images = self.d.setdefault('images', [])
        samplers = self.d.setdefault('samplers', [])
        textures = self.d.setdefault('textures', [])
        images.append(dict(bufferView=self.view(rgba(rows)), mimeType='image/png'))
        samplers.append(dict(wrapS=wrap_s, wrapT=wrap_t, magFilter=filt, minFilter=filt))
        textures.append(dict(source=len(images) - 1, sampler=len(samplers) - 1))
        return len(textures) - 1

    def mesh(self, name, pos, ix, material, uv=None, skin=False):
        a = {'POSITION': self.acc('VEC3', pos, bounds=True), 'NORMAL': self.acc('VEC3', [(0, 0, 1)] * len(pos))}
        if uv:
            a['TEXCOORD_0'] = self.acc('VEC2', uv)
            a['TANGENT'] = self.acc('VEC4', [(1, 0, 0, -1)] * len(pos))
        if skin:
            a['JOINTS_0'] = self.acc('VEC4', [(0, 1, 0, 0)] * len(pos), 'H')
            a['WEIGHTS_0'] = self.acc('VEC4', [(1, 0, 0, 0), (.5, .5, 0, 0), (0, 1, 0, 0)])
        m = len(self.d['meshes'])
        self.d['meshes'].append(dict(name=name, primitives=[dict(attributes=a, indices=self.acc('SCALAR', ix, 'H'), material=material)]))
        return self.node(name=name, mesh=m)

    def rect(self, name, left, bottom, right, top, z, mat, uv=None):
        return self.mesh(name, [(left, bottom, z), (right, bottom, z), (right, top, z), (left, top, z)],
                         [0, 1, 2, 0, 2, 3], mat, uv)

    def write(self, name):
        b = self.data + b'\0' * (-len(self.data) % 4)
        d = dict(self.d, buffers=[dict(byteLength=len(b))])
        j = json.dumps(d, separators=(',', ':'), allow_nan=False).encode()
        j += b' ' * (-len(j) % 4)
        (DEST / (name + '.glb')).write_bytes(struct.pack('<4sIIII', b'glTF', 2, 28 + len(j) + len(b), len(j), 0x4E4F534A)
                                                  + j + struct.pack('<II', len(b), 0x004E4942) + b)


def main():
    DEST.mkdir(parents=True, exist_ok=True)
    s = Scene()
    back = s.mat('Blue far crossing', (.03, .10, .75), emit=True)
    front = s.mat('Red occluder', (.73, .04, .03), emit=True)
    near = s.mat('Green near crossing', (.05, .75, .09), emit=True)
    s.mesh('Far plane crossing', [(-2.5, -2.6, -4), (3.1, -2.6, -5), (0, 4, -7)], [0, 1, 2], back)
    s.mesh('Overlapping middle', [(-1.4, -1.1, -3), (1.4, -.95, -3), (.35, 1.1, -3)], [0, 1, 2], front)
    s.mesh('Near plane crossing', [(-1.0, -.32, -2), (-.34, -.15, -1.72), (-.08, .19, -.26)], [0, 1, 2], near)
    s.write('depth-clipping')

    s = Scene()
    receiver = s.mat('Matte receiver', (.47, .47, .47), double=False)
    blocker = s.mat('Dark red blocker', (.46, .065, .04), double=False)
    s.rect('Receiver', -2.6, -2.6, 2.6, 2.6, -4.5, receiver)
    s.rect('Blocker', -.48, -.48, .48, .48, -2.7, blocker)
    s.write('shadow')

    s = Scene()
    red, green, blue, yellow = (235, 30, 35, 255), (30, 230, 65, 255), (35, 75, 230, 255), (240, 205, 25, 255)
    rows = [[red, green], [blue, yellow]]
    norm = s.tex([[(62, 128, 239, 255), (194, 128, 239, 255)], [(128, 62, 239, 255), (128, 194, 239, 255)]], 10497, 10497, 9728)
    uv = [(-.3, 1.3), (1.5, 1.3), (1.5, -.3), (-.3, -.3)]
    repeat = s.mat('Repeat and nearest', (1, 1, 1), color_tex=s.tex(rows, 10497, 10497, 9728), normal_tex=norm)
    mirror = s.mat('Mirror, clamp and linear', (1, 1, 1), color_tex=s.tex(rows, 33648, 33071, 9729), normal_tex=norm)
    s.rect('Left sampler', -1.66, -1.32, -.10, 1.32, -3, repeat, uv)
    s.rect('Right sampler', .10, -1.32, 1.66, 1.32, -3, mirror, uv)
    s.write('normals-uv')

    s = Scene()
    cover = s.tex([[(22, 240, 62, 255), (255, 30, 20, 32)], [(255, 30, 20, 32), (22, 240, 62, 255)]], 33071, 33071, 9728)
    mask = s.mat('Green alpha checker', (1, 1, 1), color_tex=cover, mode='MASK')
    opaque = s.mat('Opaque purple backing', (.35, .07, .70), emit=True)
    s.rect('Backing under alpha', -2.0, -2.0, 2.0, 2.0, -4, opaque)
    s.rect('Checker cutout', -.89, -.89, .89, .89, -2.5, mask, [(0, 1), (1, 1), (1, 0), (0, 0)])
    s.write('alpha-mask')
    s.d = copy.deepcopy(s.d)
    s.d['materials'][mask]['alphaMode'] = 'BLEND'
    s.d['materials'][mask].pop('alphaCutoff')
    s.write('alpha-blend-checker')

    s = Scene()
    def layer(name, emission, alpha=1, tex=None, double=False, mode='BLEND'):
        m = s.mat(name, (0, 0, 0), color_tex=tex, mode=mode, double=double)
        s.d['materials'][m]['pbrMetallicRoughness']['baseColorFactor'][3] = alpha
        s.d['materials'][m]['emissiveFactor'] = emission
        return m

    background = layer('Opaque base', (.035, .050, .080), mode='OPAQUE')
    rear = layer('Green, forty percent', (.02, .62, .05), alpha=.4)
    invisible = layer('Opaque depth rejects this', (.60, .60, .60), alpha=.9)
    # Factor 0.5 times vertex alpha 0.8 times left texel alpha 0 / right texel alpha 1.
    alpha = s.tex([[(255, 255, 255, 0), (255, 255, 255, 255)]], 33071, 33071, 9728)
    front = layer('Red, texture-modulated forty percent', (.64, .03, .04), alpha=.5, tex=alpha)
    s.rect('Full background', -2.5, -2.5, 2.5, 2.5, -4, background)
    s.rect('Hidden white sheet', -2, -2, 2, 2, -4.7, invisible)
    f = s.rect('Animated red sheet', -.85, -.72, .85, .72, -2.2, front, [(0,1),(1,1),(1,0),(0,0)])
    attrs=s.d['meshes'][s.d['nodes'][f]['mesh']]['primitives'][0]['attributes']
    attrs['COLOR_0']=s.acc('VEC4',[(1,1,1,.8)]*4)
    # The front sheet is declared before the green sheet so draw order cannot stand in for sorting.
    s.rect('Green sheet behind red', -.95, -.78, .95, .78, -3.0, rear)
    times=s.acc('SCALAR',[0,1],bounds=True)
    s.d['animations']=[dict(name='Slide',samplers=[
        dict(input=times,output=s.acc('VEC3',[(0,0,0),(.4,0,0)]),interpolation='LINEAR'),
        dict(input=times,output=s.acc('VEC3',[(0,0,0),(.12,0,0)]),interpolation='LINEAR')],
        channels=[dict(sampler=0,target=dict(node=f,path='translation')),dict(sampler=1,target=dict(node=0,path='translation'))])]
    s.write('blend-layers')

    s = Scene()
    bg = layer('Opaque blue-gray base', (.035, .050, .080), mode='OPAQUE')
    red = layer('Red half alpha', (.64,.03,.04), alpha=.5)
    green = layer('Green half alpha', (.02,.62,.05), alpha=.5)
    single = layer('Blue back face, single-sided', (.03,.05,.62), alpha=.6)
    double = layer('Blue back face, double-sided', (.03,.05,.62), alpha=.6, double=True)
    s.rect('Base', -2.5, -2.5, 2.5, 2.5, -4, bg)
    s.mesh('Red slopes back at the right', [(-1,-.65,-2.35),(1,-.65,-3.3),(1,.3,-3.3),(-1,.3,-2.35)], [0,1,2,0,2,3], red)
    s.mesh('Green slopes back at the left', [(-1,-.65,-3.3),(1,-.65,-2.35),(1,.3,-2.35),(-1,.3,-3.3)], [0,1,2,0,2,3], green)
    for label,x,mat in [('Invisible single back',-.85,single),('Visible double back',.08,double)]:
        s.mesh(label, [(x,.44,-2),(x+.62,.44,-2),(x+.62,.86,-2),(x,.86,-2)], [0,2,1,0,3,2], mat)
    s.write('blend-intersecting')

    s = Scene()
    mat = s.mat('Orange skinned triangle', (.80, .21, .03), emit=True)
    joint0 = s.node(name='Fixed joint')
    joint1 = s.node(name='Moving joint')
    n = s.mesh('Blended joints', [(-1.22, -.95, -3), (.3, -.95, -3), (-.86, .65, -3)], [0, 1, 2], mat, skin=True)
    s.d['nodes'][n]['skin'] = 0
    s.d['skins'] = [dict(joints=[joint0, joint1])]
    s.d['animations'] = [dict(name='Bend', samplers=[dict(input=s.acc('SCALAR', [0, 1], bounds=True),
        output=s.acc('VEC3', [(0, 0, 0), (1.3, .38, 0)]), interpolation='LINEAR')],
        channels=[dict(sampler=0, target=dict(node=joint1, path='translation'))])]
    s.write('skinning')

    lights = {'formats': [{'camera': {'name': 'GoldenCamera'}, 'area_lights_and_proxies': [{
        'name': 'Off-axis area key', 'position_m_gltf': [-1.7, 1.4, -1.1], 'direction_gltf': [1.7, -1.4, -2.8],
        'shape': 'RECTANGLE', 'size_m': .45, 'size_y_m': .35, 'linear_rgb': [1, .89, .73], 'power_w_blender': 420}]}]}
    (DEST / 'key.lights.json').write_text(json.dumps(lights, indent=2) + '\n')
    lights['formats'][0]['area_lights_and_proxies'][0]['casts_shadow'] = False
    (DEST / 'key-shadowless.lights.json').write_text(json.dumps(lights, indent=2) + '\n')


if __name__ == '__main__':
    main()
