# HYUUMANOIDO Blender bridge. Run by the app as:
#   blender --background --factory-startup --python blender_bridge.py -- job.json
# job.json: {"jobs": [{"glb": ..., "out": ..., "format": "fbx" | "blend", "normal_dx": {material: path},
#                      "toon": {"shadow_tone", "shadow_softness", "outline_m", "outline_color"} | null}]}
# For each job: import the GLB, tidy it, then write FBX (set up for Unreal
# Engine) or a .blend with textures packed. Prints one line
# "HYUU_RESULT <json>" with what each output holds.

import json
import math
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


def use_directx_normals(paths):
    for name, path in paths.items():
        mat = bpy.data.materials.get(name)
        if mat is None or not mat.use_nodes:
            continue
        for node in mat.node_tree.nodes:
            if node.type == "NORMAL_MAP":
                link = node.inputs["Color"].links[0] if node.inputs["Color"].links else None
                if link is not None and link.from_node.type == "TEX_IMAGE":
                    img = bpy.data.images.load(path, check_existing=True)
                    img.colorspace_settings.name = "Non-Color"
                    link.from_node.image = img


def socket(sockets, identifier):
    return next(s for s in sockets if s.identifier == identifier)


def toon_material(mat, toon):
    """Cel shading: light from a Diffuse BSDF, stepped through a colour ramp
    (shadow tone below the edge, full light above), times the base colour,
    shown as emission so nothing else shades it. Eyes stay flat. EEVEE only
    (Shader to RGB), like most Blender toon setups."""
    nt = mat.node_tree
    bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
    out = next((n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
    if bsdf is None or out is None:
        return False
    links = nt.links
    base_in = bsdf.inputs["Base Color"]
    base = base_in.links[0].from_socket if base_in.links else None
    alpha_in = bsdf.inputs["Alpha"]
    alpha = alpha_in.links[0].from_socket if alpha_in.links else None

    emit = nt.nodes.new("ShaderNodeEmission")
    emit.location = (bsdf.location.x + 300, bsdf.location.y - 300)
    if mat.name.startswith("Eyes"):
        color_out = base
    else:
        diffuse = nt.nodes.new("ShaderNodeBsdfDiffuse")
        diffuse.location = (bsdf.location.x - 600, bsdf.location.y - 500)
        to_rgb = nt.nodes.new("ShaderNodeShaderToRGB")
        to_rgb.location = (bsdf.location.x - 400, bsdf.location.y - 500)
        links.new(diffuse.outputs["BSDF"], to_rgb.inputs["Shader"])
        ramp = nt.nodes.new("ShaderNodeValToRGB")
        ramp.location = (bsdf.location.x - 200, bsdf.location.y - 500)
        soft = toon["shadow_softness"]
        ramp.color_ramp.interpolation = "EASE" if soft > 0.01 else "CONSTANT"
        edge, half = 0.22, max(0.005, soft * 0.15)
        t = toon["shadow_tone"]
        lo, hi = ramp.color_ramp.elements[0], ramp.color_ramp.elements[1]
        lo.position, lo.color = max(0.0, edge - half), (t, t * 0.9, t * 0.94, 1.0)
        hi.position, hi.color = min(1.0, edge + half), (1.0, 1.0, 1.0, 1.0)
        links.new(to_rgb.outputs["Color"], ramp.inputs["Fac"])
        mix = nt.nodes.new("ShaderNodeMix")
        mix.location = (bsdf.location.x + 100, bsdf.location.y - 300)
        mix.data_type = "RGBA"
        mix.blend_type = "MULTIPLY"
        socket(mix.inputs, "Factor_Float").default_value = 1.0
        a = socket(mix.inputs, "A_Color")
        if base is not None:
            links.new(base, a)
        else:
            a.default_value = base_in.default_value
        links.new(ramp.outputs["Color"], socket(mix.inputs, "B_Color"))
        color_out = socket(mix.outputs, "Result_Color")
    if color_out is not None:
        links.new(color_out, emit.inputs["Color"])
    else:
        emit.inputs["Color"].default_value = base_in.default_value
    surface = emit.outputs["Emission"]
    if alpha is not None:
        transparent = nt.nodes.new("ShaderNodeBsdfTransparent")
        mixs = nt.nodes.new("ShaderNodeMixShader")
        links.new(alpha, mixs.inputs["Fac"])
        links.new(transparent.outputs["BSDF"], mixs.inputs[1])
        links.new(surface, mixs.inputs[2])
        surface = mixs.outputs["Shader"]
    links.new(surface, out.inputs["Surface"])
    return True


def toon_outline(toon):
    """Ink outline: an inverted hull (Solidify, flipped normals, outline
    material with backface culling) on the body and clothes, after the
    armature so it follows every pose."""
    width = toon["outline_m"]
    if width <= 0:
        return
    mat = bpy.data.materials.new("Outline")
    mat.use_nodes = True
    mat.use_backface_culling = True
    nt = mat.node_tree
    nt.nodes.clear()
    emit = nt.nodes.new("ShaderNodeEmission")
    emit.inputs["Color"].default_value = (*toon["outline_color"], 1.0)
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    nt.links.new(emit.outputs["Emission"], out.inputs["Surface"])
    for o in bpy.data.objects:
        if o.type != "MESH" or not (o.name == "Body" or any(m and m.name.startswith("Clothing_") for m in o.data.materials)):
            continue
        o.data.materials.append(mat)
        mod = o.modifiers.new("Outline", "SOLIDIFY")
        mod.thickness = width
        mod.offset = 1.0
        mod.use_flip_normals = True
        mod.use_rim = False
        mod.material_offset = len(o.data.materials) - 1


def toon_scene():
    """EEVEE (Shader to RGB needs it), flat colour management and a key light."""
    scene = bpy.context.scene
    for engine in ("BLENDER_EEVEE", "BLENDER_EEVEE_NEXT"):
        try:
            scene.render.engine = engine
            break
        except TypeError:
            continue
    scene.view_settings.view_transform = "Standard"
    light = bpy.data.lights.new("Key", "SUN")
    light.energy = 3.0
    # Cel shading from the light's angle only: cast shadows add speckle on the steps.
    light.use_shadow = False
    sun = bpy.data.objects.new("Key", light)
    sun.rotation_euler = (math.radians(50), 0.0, math.radians(20))
    scene.collection.objects.link(sun)
    if scene.world is None:
        scene.world = bpy.data.worlds.new("World")
    scene.world.color = (0.05, 0.05, 0.05)


def flat_materials():
    """FBX keeps only basic material values: no shine, fully rough."""
    for mat in bpy.data.materials:
        bsdf = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None) if mat.use_nodes else None
        if bsdf is None:
            continue
        bsdf.inputs["Roughness"].default_value = 1.0
        for key in ("Specular IOR Level", "Specular"):
            if key in bsdf.inputs:
                bsdf.inputs[key].default_value = 0.0
        for key in ("Subsurface Weight", "Subsurface"):
            if key in bsdf.inputs:
                bsdf.inputs[key].default_value = 0.0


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
    toon = sorted(m.name for m in bpy.data.materials if m.use_nodes and any(n.bl_idname == "ShaderNodeShaderToRGB" for n in m.node_tree.nodes))
    arm = next((o for o in bpy.data.objects if o.type == "ARMATURE"), None)
    shape_keys = {o.name: (len(o.data.shape_keys.key_blocks) - 1 if o.data.shape_keys else 0) for o in meshes}
    return {
        "meshes": sorted(o.name for o in meshes),
        "bones": len(arm.data.bones) if arm else 0,
        "shape_keys": shape_keys,
        "materials": sorted(m.name for m in bpy.data.materials if m.users > 0),
        "images": len([i for i in bpy.data.images if i.users > 0]),
        "toon_materials": toon,
        "outline": any(md.type == "SOLIDIFY" for o in meshes for md in o.modifiers),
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
    toon = job.get("toon")
    if not toon:
        add_subsurface()
    if job["format"] == "fbx":
        use_directx_normals(job.get("normal_dx") or {})
        if toon:
            flat_materials()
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
        if toon:
            for mat in [m for m in bpy.data.materials if m.users > 0 and m.use_nodes]:
                toon_material(mat, toon)
            toon_outline(toon)
            toon_scene()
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


def convert(src, out):
    """An FBX model (a garment to import) as a plain GLB: meshes and textures only."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=src)
    if not any(o.type == "MESH" for o in bpy.data.objects):
        raise RuntimeError("the FBX has no meshes")
    bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", export_apply=True, export_skins=False, export_morph=False, export_animations=False, export_image_format="AUTO")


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
    for c in job.get("convert", []):
        try:
            convert(c["src"], c["out"])
            results.append({"out": c["out"], "ok": True})
        except Exception as e:
            results.append({"out": c["out"], "ok": False, "error": str(e)})
    for path in job.get("check", []):
        try:
            results.append({"out": path, "ok": True, "reimported": check(path)})
        except Exception as e:
            results.append({"out": path, "ok": False, "error": str(e)})
    print("HYUU_RESULT " + json.dumps(results))


main()
