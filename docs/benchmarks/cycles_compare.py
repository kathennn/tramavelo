"""Blender 4.3.2 background benchmark for the original Orbital Relay demo.

Run as:
  blender -b -t 2 --python docs/benchmarks/cycles_compare.py -- \
    --scene examples/orbital-relay.glb --lights examples/orbital-relay.lights.json \
    --out /tmp/orbital-cycles --frames 0,12,24,36,48,60,72,84,95 --samples 16
"""
import argparse
from pathlib import Path
import json
import sys
import time

import bpy
from mathutils import Matrix, Vector


def args():
    p = argparse.ArgumentParser()
    p.add_argument('--scene', type=Path, required=True)
    p.add_argument('--lights', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--frames', default='0,12,24,36,48,60,72,84,95')
    p.add_argument('--samples', type=int, default=16)
    p.add_argument('--threads', type=int, default=2)
    p.add_argument('--no-denoise', action='store_true')
    return p.parse_args(sys.argv[sys.argv.index('--') + 1:])


def gltf_to_blender(v):
    return Vector((v[0], -v[2], v[1]))


def setup(a):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.fps = 24
    scene.render.fps_base = 1
    scene.render.engine = 'CYCLES'
    scene.cycles.device = 'CPU'
    scene.cycles.samples = a.samples
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = not a.no_denoise
    if not a.no_denoise:
        scene.cycles.denoiser = 'OPENIMAGEDENOISE'
        if hasattr(scene.cycles, 'denoising_use_gpu'):
            scene.cycles.denoising_use_gpu = False
    scene.cycles.max_bounces = 6
    scene.cycles.diffuse_bounces = 3
    scene.cycles.glossy_bounces = 4
    scene.cycles.seed = 43
    scene.render.threads_mode = 'FIXED'
    scene.render.threads = a.threads
    scene.render.use_persistent_data = True
    scene.render.resolution_percentage = 100
    scene.render.resolution_x = 768
    scene.render.resolution_y = 432
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGB'
    scene.render.image_settings.color_depth = '8'
    scene.render.image_settings.compression = 15
    scene.render.film_transparent = False
    scene.render.dither_intensity = 0
    scene.display_settings.display_device = 'sRGB'
    scene.view_settings.view_transform = 'AgX'
    scene.view_settings.look = 'AgX - Medium High Contrast'
    scene.view_settings.exposure = 0
    scene.view_settings.gamma = 1
    scene.world = bpy.data.worlds.new('Benchmark World')
    scene.world.use_nodes = True
    bg = scene.world.node_tree.nodes.get('Background')
    bg.inputs['Color'].default_value = (0.035, 0.048, 0.070, 1)
    bg.inputs['Strength'].default_value = 0.5
    loaded_at = time.perf_counter()
    bpy.ops.import_scene.gltf(filepath=str(a.scene.resolve()))
    loaded_s = time.perf_counter() - loaded_at
    cameras = [o for o in scene.objects if o.type == 'CAMERA']
    if len(cameras) != 1:
        raise RuntimeError(f'expected one camera, found {len(cameras)}')
    scene.camera = cameras[0]
    # Force the same glTF vertical field of view independently of Blender sensor-fit defaults.
    scene.camera.data.sensor_fit = 'VERTICAL'
    scene.camera.data.angle_y = 0.61
    lighting = json.loads(a.lights.read_text())['formats'][0]['area_lights_and_proxies']
    axes = []
    for spec in lighting:
        normal = Vector(spec['direction_gltf']).normalized()
        ref = Vector((0, 0, 1)) if abs(normal.y) > .98 else Vector((0, 1, 0))
        right = normal.cross(ref).normalized()
        up = right.cross(normal).normalized()
        basis = Matrix((gltf_to_blender(right), gltf_to_blender(up), gltf_to_blender(-normal))).transposed()
        light = bpy.data.lights.new(spec['name'], 'AREA')
        light.shape = spec['shape']
        light.size = spec['size_m']
        if light.shape == 'RECTANGLE':
            light.size_y = spec['size_y_m']
        light.energy = spec['power_w_blender']
        light.color = spec['linear_rgb']
        obj = bpy.data.objects.new(spec['name'], light)
        scene.collection.objects.link(obj)
        obj.location = gltf_to_blender(spec['position_m_gltf'])
        obj.rotation_euler = basis.to_euler()
        axes.append({'name':spec['name'], 'position_m_gltf':spec['position_m_gltf'], 'emission_direction_gltf':list(normal), 'local_x_in_gltf_world':list(right), 'local_y_in_gltf_world':list(up)})
    look = dict(area_lights=axes, world={'nodes':[{'type':'BACKGROUND','inputs':{'Color':{'default':[.035,.048,.070,1]},'Strength':{'default':.5}}}]}, color_management={'view_transform':'AgX','look':'AgX - Medium High Contrast','display_device':'sRGB','exposure_ev':0,'gamma':1})
    (a.out/'tramavelo-look.json').write_text(json.dumps(look, indent=2) + '\n')
    return scene, loaded_s


def main():
    a = args()
    a.out.mkdir(parents=True, exist_ok=True)
    setup_at = time.perf_counter()
    scene, loaded_s = setup(a)
    setup_s = time.perf_counter() - setup_at
    ids = [int(x) for x in a.frames.split(',')]
    poses = []
    warm_at = time.perf_counter()
    scene.frame_set(ids[0])
    scene.render.filepath = str((a.out/'warmup.png').resolve())
    bpy.ops.render.render(write_still=True)
    warm_s = time.perf_counter() - warm_at
    t = time.perf_counter()
    for f in ids:
        s = time.perf_counter()
        scene.frame_set(f)
        camera = scene.camera.evaluated_get(bpy.context.evaluated_depsgraph_get())
        pose = list(camera.matrix_world.translation)
        scene.render.filepath = str((a.out/f'frame-{f:06}.png').resolve())
        bpy.ops.render.render(write_still=True)
        poses.append(dict(frame=f, elapsed_s=time.perf_counter()-s, camera_position_blender=pose))
    elapsed = time.perf_counter()-t
    data = {'app':bpy.app.version_string, 'build':bpy.app.build_hash.decode(), 'device':scene.cycles.device, 'threads':a.threads, 'samples':a.samples, 'denoise':not a.no_denoise, 'resolution':[768,432], 'format':'8-bit RGB PNG', 'fps':24, 'animation':'Motion', 'setup_s':setup_s,'gltf_import_s':loaded_s,'warmup_s':warm_s,'active_s':elapsed,'avg_s':elapsed/len(poses),'frames':poses}
    (a.out/'cycles-report.json').write_text(json.dumps(data, indent=2) + '\n')
    print('CYCLES_REPORT',json.dumps(data),flush=True)


if __name__ == '__main__':
    main()
