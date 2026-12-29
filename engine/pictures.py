import io, gzip, base64, re
from pathlib import Path
RAW='dng nef nrw cr2 cr3 crw arw sr2 srf raf rw2 orf pef dcr kdc mrw raw rwl srw x3f 3fr erf mef mos iiq'.split()
FORMATS='jpg jpeg png webp heic heif avif avifs heics heifs hif gif apng bmp dib tiff tif jfif jpe ico icns svg svgz psd pcx dcx tga dds ppm pgm pbm pnm qoi jp2 j2k jpf jpx jpc j2c blp cur fits fit fli flc gbr im mpo pcd pfm sgi rgb rgba bw ras xbm xpm wmf emf'.split()+RAW
TARGETS='jpg png webp pdf heic avif gif bmp tiff ico icns jp2 tga dds pcx ppm pgm pbm qoi xbm'.split()
def routes():
    out={}
    for s in FORMATS:
        default='png' if s in ['jpg','jpe','jpeg','jfif','ico','svg','svgz','webp','psd'] else 'jpg'
        if s in ('gif','apng'): default='webp'
        opts=[default]+[x for x in TARGETS if x!=default]
        out[s]=[x for x in opts if x!=s]
    return out

def load_svg(path):
    import resvg_py
    from lxml import etree as ET
    with (gzip.open if path.suffix.lower()=='.svgz' else open)(path,'rb') as f:
        data=f.read(16_000_001)
    if len(data)>16_000_000:
        raise ValueError('SVG завеликий. Максимум 16 МБ без стиснення.')
    root=ET.fromstring(data,parser=ET.XMLParser(resolve_entities=False,load_dtd=False,no_network=True))
    if root.getroottree().docinfo.internalDTD and root.getroottree().docinfo.internalDTD.entities():
        raise ValueError('SVG із зовнішніми сутностями не підтримується.')
    if ET.QName(root).localname!='svg': raise ValueError('Файл не містить SVG.')
    for el in root.iter():
        if not isinstance(el.tag,str): continue
        for k,v in list(el.attrib.items()):
            if k.split('}')[-1].lower() in ('href','src') and not v.lower().strip().startswith(('#','data:image/png;base64,','data:image/jpeg;base64,','data:image/webp;base64,')):
                del el.attrib[k]
    def num(n,default):
        m=re.match(r'^[\s+]*([0-9.eE+-]+)',root.get(n,''))
        return max(1,float(m.group(1))) if m else default
    box=[float(v) for v in root.get('viewBox','0 0 1024 1024').replace(',',' ').split()]
    w,h=num('width',box[2]),num('height',box[3])
    if w*h>80_000_000 or max(w,h)>24000:
        raise ValueError('Полотно SVG завелике. Зменште його розміри.')
    return io.BytesIO(resvg_py.svg_to_bytes(svg_string=ET.tostring(root,encoding='unicode'),width=round(w),height=round(h),font_family='Arial'))

def convert(src,dst,target,options):
    from PIL import Image,ImageOps
    from pillow_heif import register_heif_opener
    register_heif_opener()
    source=src.suffix.lower()[1:]
    if source in RAW:
        import rawpy
        with rawpy.imread(str(src)) as raw:
            img=Image.fromarray(raw.postprocess(use_camera_wb=True))
    else:
        img=Image.open(load_svg(src) if source in ('svg','svgz') else src)
    quality=options.get('quality',90)
    scale=options.get('scale',100)/100.
    def prepare(page):
        im=ImageOps.exif_transpose(page)
        alpha='A' in im.getbands() or 'transparency' in im.info
        im=im.convert('RGBA' if alpha else 'RGB')
        if scale!=1.:
            w,h=max(1,round(im.width*scale)),max(1,round(im.height*scale))
            if w*h>120_000_000:
                raise ValueError('Після масштабування зображення завелике.')
            im=im.resize((w,h),Image.Resampling.LANCZOS)
        if alpha and target in ('jpg','pdf','bmp','ppm','pgm','pbm','pcx','xbm'):
            base=Image.new('RGB',im.size,'white')
            base.paste(im,(0,0),im.getchannel('A'))
            im=base
        if target in ('xbm','pbm'): im=im.convert('1')
        if target=='pgm': im=im.convert('L')
        im.info.clear()
        return im
    with img:
        count=getattr(img,'n_frames',1)
        if count>1 and target in ('webp','gif','tiff','pdf'):
            if count>2500 or img.width*img.height*count*max(1,scale**2)>135_000_000:
                raise ValueError('Забагато кадрів для цієї операції. Виберіть відео або формат одного кадру.')
            frames=[]; times=[]; pixels=0; loop=img.info.get('loop',0)
            for i in range(int(bool(img.info.get('default_image',False))),count):
                img.seek(i)
                frames.append(prepare(img))
                times.append(round(img.info.get('duration',100)))
                pixels+=frames[-1].width*frames[-1].height
                if pixels>135_000_000: raise ValueError('Кадри потребують забагато пам’яті.')
            kw={'save_all':True,'append_images':frames[1:]}
            if target in ('webp','gif'): kw.update(duration=times,loop=loop)
            if target in ('webp','pdf'): kw['quality']=quality
            if target=='pdf': kw['resolution']=144
            frames[0].save(dst,**kw)
            return
        im=prepare(img)
        kw={}
        if target in ('webp','jpg','heic','avif','pdf'): kw['quality']=quality
        if target=='avif': kw['speed']=7
        if target=='jpg': kw.update(optimize=True,subsampling=0 if quality>=90 else -1)
        if target=='pdf': kw['resolution']=144
        if target=='tiff': kw['compression']='tiff_deflate'
        if target in ('ico','icns'):
            n=256 if target=='ico' else 1024
            im=ImageOps.pad(im.convert('RGBA'),(n,n),method=Image.Resampling.LANCZOS,color=(0,0,0,0))
        if target=='heic': kw['format']='HEIF'
        im.save(dst,**kw)
        if count>1: return 'Збережено лише перший кадр або сторінку.'

