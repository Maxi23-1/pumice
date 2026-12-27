# Artwork

The icons and landscapes of Pumice are ours: these scripts build every scene from cubes and render it with
[Blender](https://www.blender.org) (5.2, Cycles). Nothing comes from Minecraft, a mod or another launcher. They are under the
same licence as the rest of the repository.

```console
$ blender -b --factory-startup -P art/icons.py -- out/icons
$ blender -b --factory-startup -P art/covers.py -- out/covers
$ python art/pack.py out/covers out/icons
```

* `voxel.py`: cubes, materials, light and camera shared by both.
* `icons.py`: the 47 pictures for instances. Add a function, and a line with its background to `ICONS` in `apps/desktop/src/ui/art.tsx`.
* `covers.py`: the 16 landscapes. Add its name to `COVERS` in `apps/desktop/src/ui/landscape.tsx`.
* `pack.py`: makes the WebP files the app ships. Needs Pillow.

## The logo

`logo/icon.png` and `logo/wordmark.png` are the originals. `python art/logo.py` makes every other size from them: the icons of the
program, the pictures in the app, the pixel version of the Blocks style and the one of the README.
