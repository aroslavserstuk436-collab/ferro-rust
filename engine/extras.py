import io
FONTS='ttf otf woff woff2'.split()
MODELS='stl obj ply off glb gltf'.split()
def routes():
    r={s:[v for v in ['woff2','woff','ttx']+(['ttf','otf'] if s.startswith('woff') else []) if v!=s] for s in FONTS}
    r.update({s:[v for v in MODELS if v!=s] for s in MODELS})
    return r

def convert(src,dst,target,options):
    s=src.suffix.lower()[1:]
    if s in FONTS:
        from fontTools.ttLib import TTFont
        with TTFont(src,recalcTimestamp=False) as font:
            if target=='ttx':
                font.saveXML(dst)
                return
            if target in ('otf','ttf'):
                actual='otf' if font.sfntVersion=='OTTO' else 'ttf'
                if target!=actual:
                    raise ValueError('Цей шрифт має контури '+actual.upper()+'. Виберіть '+actual.upper()+' для розпакування.')
                font.flavor=None
            else: font.flavor=target
            font.save(dst)
        return
    import trimesh
    if src.stat().st_size>300_000_000: raise ValueError('Розмір моделі перевищує 300 МБ.')
    try:
        scene=trimesh.load_scene(file_obj=io.BytesIO(src.read_bytes()),file_type=s,
                    resolver={}, allow_remote=False, skip_materials=True,process=False)
        if not scene.geometry: raise ValueError()
        if target=='gltf':
            data=trimesh.exchange.gltf.export_gltf(scene,embed_buffers=True)
            dst.write_bytes(data['model.gltf'])
        elif target=='glb': dst.write_bytes(trimesh.exchange.gltf.export_glb(scene))
        else:
            mesh=scene.to_mesh()
            if target=='obj': dst.write_text(trimesh.exchange.obj.export_obj(mesh,include_texture=False),encoding='utf8')
            else: mesh.export(str(dst),file_type=target)
    except Exception:
        raise ValueError('Не вдалося прочитати геометрію. Виберіть модель із вбудованими даними, без зовнішніх файлів.')
    return 'Збережено геометрію. Текстури, матеріали, анімація й структура сцени можуть змінитися.'

