#!/usr/bin/env python3
"""Build a test display LUT from Blender's supplied OCIO tree, not a renderer dependency."""
import json
import struct
import sys
import numpy as np
import PyOpenColorIO as ocio

N = 65
DOMAIN = 18.0
config_path, settings_path, output = sys.argv[1:]
settings = json.load(open(settings_path))['color_management']
config = ocio.Config.CreateFromFile(config_path)
view = ocio.DisplayViewTransform(src=config.getColorSpace('scene_linear').getName(),
                                display=settings['display_device'], view=settings['view_transform'])
pipe = ocio.LegacyViewingPipeline()
pipe.setDisplayViewTransform(view)
pipe.setLooksOverride(settings['look'])
pipe.setLooksOverrideEnabled(True)
proc = pipe.getProcessor(config, config.getCurrentContext()).getDefaultCPUProcessor()
points = DOMAIN*np.linspace(0.,1.,N,dtype=np.float32)**4
rgb = np.stack(np.meshgrid(points, points, points,indexing='ij'), axis=-1).reshape((-1,3)).astype(np.float32)
proc.applyRGB(rgb)
with open(output,'wb') as f:
    f.write(struct.pack('<4sIf', b'AGX1', N, DOMAIN))
    f.write(rgb.astype('<f4',copy=False).tobytes())
print('AgX sample gray:',proc.applyRGB([0.18,0.18,0.18]), 'lut shape',rgb.shape)
