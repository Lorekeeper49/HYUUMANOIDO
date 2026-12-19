# HYUUMANOIDO Blender bridge. Run by the app as:
#   blender --background --factory-startup --python blender_bridge.py -- job.json
# job.json: {"jobs": [{"glb": ..., "out": ..., "format": "fbx" | "blend", "normal_dx": ... | null}]}
# For each job: import the GLB, tidy it, then write FBX (set up for Unreal
# Engine) or a .blend with textures packed. Prints one line
# "HYUU_RESULT <json>" with what each output holds.

import json
import sys

import bpy


def tidy():
    """Name the armature 'Armature' (Unreal then adds no extra root bone)
    and remove the empty the glTF root node became."""
    arm = next((o for o in bpy.data.objects if o.type == "ARMATURE"), None)
    if arm is not None:
        arm.name = "Armature"
        arm.data.name = "Armature"
        # The glTF importer draws bones with a helper mesh; drop it so it isn't exported.
        shapes = {pb.custom_shape for pb in arm.pose.bones if pb.custom_shape is not None}
        for pb in arm.pose.bones:
            pb.custom_shape = None
        for o in shapes:
            bpy.data.objects.remove(o, do_unlink=True)
    for empty in [o for o in bpy.data.objects if o.type == "EMPTY"]:
        for child in list(empty.children):
            mw = child.matrix_world.copy()
            child.parent = None
            child.matrix_world = mw
        bpy.data.objects.remove(empty, do_unlink=True)
    return arm


def skin_bsdf():
    mat = bpy.data.materials.get("Skin")
    if mat is None or not mat.use_nodes:
        return None, None
    bsdf = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
    return mat, bsdf


def add_subsurface():
    _, bsdf = skin_bsdf()
    if bsdf is None:
        return
    for key, value in (("Subsurface Weight", 0.15), ("Subsurface Scale", 0.004)):
        if key in bsdf.inputs:
            bsdf.inputs[key].default_value = value


def use_directx_normal(path):
    mat, _ = skin_bsdf()
    if mat is None or not path:
        return
    for node in mat.node_tree.nodes:
        if node.type == "NORMAL_MAP":
            link = node.inputs["Color"].links[0] if node.inputs["Color"].links else None
            if link is not None and link.from_node.type == "TEX_IMAGE":
                img = bpy.data.images.load(path)
                img.colorspace_settings.name = "Non-Color"
                link.from_node.image = img


def to_centimetres(arm):
    """Unreal works in centimetres: scene unit 0.01, objects scaled up and applied."""
    scene = bpy.context.scene
    scene.unit_settings.system = "METRIC"
    scene.unit_settings.scale_length = 0.01
    roots = [o for o in bpy.data.objects if o.parent is None]
    for o in roots:
        o.scale = (o.scale[0] * 100.0, o.scale[1] * 100.0, o.scale[2] * 100.0)
    bpy.ops.object.select_all(action="SELECT")
    bpy.context.view_layer.objects.active = arm if arm is not None else (roots[0] if roots else None)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)


def stats():
    meshes = [o for o in bpy.data.objects if o.type == "MESH"]
    arm = next((o for o in bpy.data.objects if o.type == "ARMATURE"), None)
    shape_keys = {o.name: (len(o.data.shape_keys.key_blocks) - 1 if o.data.shape_keys else 0) for o in meshes}
    return {
        "meshes": sorted(o.name for o in meshes),
        "bones": len(arm.data.bones) if arm else 0,
        "shape_keys": shape_keys,
        "materials": sorted(m.name for m in bpy.data.materials if m.users > 0),
        "images": len([i for i in bpy.data.images if i.users > 0]),
        "height": max((max((o.matrix_world @ v.co).z for v in o.data.vertices) for o in meshes if o.name == "Body"), default=0.0),
    }


def import_glb(path):
    try:
        bpy.ops.import_scene.gltf(filepath=path, bone_heuristic="BLENDER")
    except TypeError:
        bpy.ops.import_scene.gltf(filepath=path)


def run(job):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    import_glb(job["glb"])
    arm = tidy()
    add_subsurface()
    if job["format"] == "fbx":
        use_directx_normal(job.get("normal_dx"))
        to_centimetres(arm)
        bpy.ops.export_scene.fbx(
            filepath=job["out"],
            use_selection=False,
            object_types={"ARMATURE", "MESH"},
            apply_unit_scale=True,
            apply_scale_options="FBX_SCALE_NONE",
            add_leaf_bones=False,
            use_armature_deform_only=False,
            bake_anim=False,
            mesh_smooth_type="FACE",
            use_tspace=True,
            path_mode="COPY",
            embed_textures=True,
        )
    else:
        bpy.ops.file.pack_all()
        bpy.ops.wm.save_as_mainfile(filepath=job["out"], compress=True)
    return stats()


def check(path):
    """Re-import an output and report what it holds (for tests)."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if path.lower().endswith(".fbx"):
        bpy.ops.import_scene.fbx(filepath=path)
    else:
        bpy.ops.wm.open_mainfile(filepath=path)
    return stats()


def main():
    args = sys.argv[sys.argv.index("--") + 1 :]
    with open(args[0], encoding="utf-8") as f:
        job = json.load(f)
    results = []
    for j in job.get("jobs", []):
        try:
            results.append({"out": j["out"], "ok": True, "made": run(j)})
        except Exception as e:  # report and carry on with the next job
            results.append({"out": j["out"], "ok": False, "error": str(e)})
    for path in job.get("check", []):
        try:
            results.append({"out": path, "ok": True, "reimported": check(path)})
        except Exception as e:
            results.append({"out": path, "ok": False, "error": str(e)})
    print("HYUU_RESULT " + json.dumps(results))


main()
