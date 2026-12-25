"""Make original synthetic GLBs and a matched Blender reference for issue #1."""
import argparse
import json
import math
from pathlib import Path
import sys
import time

import bpy
from mathutils import Vector

SIZE = (192, 144)
CASES = ('baseline', 'rough-floor', 'normal-map', 'warm-fill', 'shadowless-fill')
TINT = (1.0, 0.57, 0.31)


def write(path, value):
    path.write_text(json.dumps(value, indent=2) + '\n')


def gltf(v):
    return [v.x, v.z, -v.y]


def mat(name, rgb, roughness, metal=0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    node = m.node_tree.nodes.get('Principled BSDF')
    node.inputs['Base Color'].default_value = (*rgb, 1)
    node.inputs['Roughness'].default_value = roughness
    node.inputs['Metallic'].default_value = metal
    return m


def block(name, center, dims, material):
    bpy.ops.mesh.primitive_cube_add(size=1, location=center)
    o = bpy.context.object
    o.name = name
    o.dimensions = dims
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    o.data.materials.append(material)
    return o


def area(name, position, aim, power, tint, size):
    data = bpy.data.lights.new(name, 'AREA')
    data.shape = 'RECTANGLE'
    data.size, data.size_y = size
    data.energy = power
    data.color = tint
    ob = bpy.data.objects.new(name, data)
    bpy.context.scene.collection.objects.link(ob)
    ob.location = position
    ob.rotation_euler = (Vector(aim) - ob.location).to_track_quat('-Z', 'Y').to_euler()
    return ob


def describe_light(ob):
    rotation = ob.rotation_euler.to_quaternion()
    pos, direction = gltf(ob.location), gltf(rotation @ Vector((0, 0, -1)))
    axes = dict(name=ob.name, position_m_gltf=pos, emission_direction_gltf=direction,
                local_x_in_gltf_world=gltf(rotation @ Vector((1, 0, 0))),
                local_y_in_gltf_world=gltf(rotation @ Vector((0, 1, 0))))
    entry = dict(name=ob.name, position_m_gltf=pos, direction_gltf=direction, shape='RECTANGLE',
                 size_m=ob.data.size, size_y_m=ob.data.size_y, power_w_blender=ob.data.energy,
                 linear_rgb=list(ob.data.color), blender_casts_shadow=ob.data.use_shadow)
    return entry, axes


def normal_texture(out, material):
    tree = material.node_tree
    img = bpy.data.images.new('Synthetic tangent normal', width=32, height=32, alpha=False)
    img.colorspace_settings.name = 'Non-Color'
    data = []
    for y in range(32):
        for x in range(32):
            a = .30 * math.sin(2 * math.pi * x / 8)
            b = .23 * math.cos(2 * math.pi * y / 11)
            data.extend([.5 + .5*a, .5 + .5*b, .5 + .5*math.sqrt(1-a*a-b*b), 1.0])
    img.pixels.foreach_set(data)
    img.filepath_raw = str(out / 'normal.png')
    img.file_format = 'PNG'
    img.save()
    img.pack()
    tex = tree.nodes.new('ShaderNodeTexImage')
    tex.image = img
    normal = tree.nodes.new('ShaderNodeNormalMap')
    tree.links.new(tex.outputs['Color'], normal.inputs['Color'])
    socket = tree.nodes.get('Principled BSDF').inputs['Normal']
    return tree, normal, socket


def setup(out, samples):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = 'CYCLES'
    scene.cycles.device = 'CPU'
    scene.cycles.samples = samples
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 5
    scene.cycles.diffuse_bounces = 3
    scene.cycles.glossy_bounces = 3
    scene.cycles.seed = 41
    scene.render.threads_mode = 'FIXED'
    scene.render.threads = 2
    scene.render.resolution_x, scene.render.resolution_y = SIZE
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGB'
    scene.render.image_settings.color_depth = '8'
    scene.render.dither_intensity = 0
    scene.display_settings.display_device = 'sRGB'
    scene.view_settings.view_transform = 'AgX'
    scene.view_settings.look = 'AgX - Medium High Contrast'
    scene.view_settings.exposure = 0
    scene.view_settings.gamma = 1
    scene.world = bpy.data.worlds.new('Neutral dark world')
    scene.world.use_nodes = True
    bg = scene.world.node_tree.nodes.get('Background')
    bg.inputs['Color'].default_value = (.045, .045, .045, 1)
    bg.inputs['Strength'].default_value = .35
    floor = mat('Specular floor', (.35, .37, .40), .14, .22)
    clay = mat('Warm neutral clay', (.64, .33, .23), .48)
    base = mat('Matte charcoal', (.12, .13, .15), .77)
    block('Floor', (0, 0, -.07), (8, 9, .14), floor)
    block('Backdrop', (0, 3.7, 2), (8, .1, 4), base)
    block('Off-axis blocker', (-1.11, -.24, .55), (.30, .94, 1.1), base)
    bpy.ops.mesh.primitive_uv_sphere_add(segments=48, ring_count=24, radius=.74, location=(.30, .43, .75))
    sphere = bpy.context.object
    sphere.name = 'Clay target, no subsurface shader'
    sphere.data.materials.append(clay)
    for face in sphere.data.polygons:
        face.use_smooth = True
    tree, normal, socket = normal_texture(out, clay)
    bpy.ops.object.camera_add(location=(3.0, -6.4, 3.15))
    camera = bpy.context.object
    camera.name = 'GoldenCamera'
    camera.rotation_euler = (Vector((0.05, .23, .50)) - camera.location).to_track_quat('-Z', 'Y').to_euler()
    camera.data.sensor_fit = 'VERTICAL'
    camera.data.lens = 46
    scene.camera = camera
    lights = [area('White key', (1.5, -.25, 3.15), (.15, .45, .03), 235, (1, 1, 1), (1.4, .83)),
              area('Close fill', (-2.15, -.62, 1.42), (.25, .39, .55), 125, (1, 1, 1), (.51, .49))]
    return scene, floor, tree, normal, socket, lights


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--samples', type=int, default=32)
    p.add_argument('--cases', nargs='+', choices=CASES, default=CASES)
    p.add_argument('--eevee', action='store_true', help='also render the shadow-casting and shadowless fill in EEVEE')
    a = p.parse_args(sys.argv[sys.argv.index('--') + 1:])
    out = a.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    scene, floor, tree, normal, socket, lights = setup(out, a.samples)
    base = dict(version=bpy.app.version_string, hash=bpy.app.build_hash.decode(), cpu_samples=a.samples,
                threads=2, dimensions=SIZE, cases={})
    for case in a.cases:
        floor.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value = .65 if case == 'rough-floor' else .14
        for link in list(socket.links):
            tree.links.remove(link)
        if case == 'normal-map':
            tree.links.new(normal.outputs['Normal'], socket)
        lights[-1].data.color = TINT if case in ('warm-fill', 'shadowless-fill') else (1, 1, 1)
        lights[-1].data.use_shadow = case != 'shadowless-fill'
        manifest, axes = zip(*(describe_light(light) for light in lights))
        write(out/(case+'.lights.json'), {'formats':[{'camera':{'name':scene.camera.name}, 'area_lights_and_proxies':manifest}]})
        write(out/(case+'.look.json'), dict(area_lights=axes,
            world={'nodes':[{'type':'BACKGROUND','inputs':{'Color':{'default':[.045,.045,.045,1]},'Strength':{'default':.35}}}]},
            color_management={'view_transform':'AgX','look':'AgX - Medium High Contrast','display_device':'sRGB','exposure_ev':0,'gamma':1}))
        bpy.ops.export_scene.gltf(filepath=str(out/(case+'.glb')), export_format='GLB', export_cameras=True,
                                  export_lights=False, export_tangents=True, export_animations=False)
        app = 'BLENDER_EEVEE_NEXT' if a.eevee else 'CYCLES'
        # Cycles has no supported per-light shadow toggle in this build; compare the toggle only in EEVEE.
        if app == 'CYCLES' and case == 'shadowless-fill':
            continue
        scene.render.engine = app
        scene.render.filepath = str(out/(('eevee-' if a.eevee else 'cycles-')+case+'.png'))
        t = time.perf_counter()
        bpy.ops.render.render(write_still=True)
        base['cases'][case] = dict(engine=app, wall_s=time.perf_counter()-t, path=Path(scene.render.filepath).name)
        write(out/(('eevee' if a.eevee else 'cycles')+'-report.json'), base)


if __name__ == '__main__':
    main()
