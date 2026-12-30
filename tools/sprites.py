"""Rebuild assets/sprites.z for GPUI using Pillow and resvg-py."""
from pathlib import Path
from PIL import Image
from io import BytesIO
import math,json,resvg_py,struct,zlib
base=Path(__file__).resolve().parent
paths=json.loads((base.parent/'assets/icons.json').read_text('utf8')).items()
out=bytearray()
def put(key,im):
    im=im.convert('RGBA')
    out.extend(key.encode()+b'\0'+struct.pack('<HH',*im.size)+im.tobytes('raw','BGRA'))
def svg(w,h,view,content):
    return Image.open(BytesIO(resvg_py.svg_to_bytes(svg_string=f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {view}">{content}</svg>')))
for name,d in paths:
    for suffix,c in [('', '#f3f5f4'),('d','#11271e'),('g','#65e6ae'),('l','#00895f')]:
        fill=c if name in ('prev','next','play','pause') else 'none'
        put(name+suffix,svg(64,64,'24 24',f'<path d="{d}" stroke="{c}" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="{fill}"/>'))
put('brand',Image.open(base.parent/'assets/app.png').resize((300,300),Image.Resampling.LANCZOS))
waves='<defs><linearGradient id="wave"><stop stop-color="#30ceaf"/><stop offset=".32" stop-color="#5af5b2"/><stop offset=".5" stop-color="#5af5b2" stop-opacity=".08"/><stop offset=".68" stop-color="#48dfae"/><stop offset="1" stop-color="#00acc5"/></linearGradient><radialGradient id="r"><stop stop-color="#13dc94" stop-opacity=".2"/><stop offset="1" stop-color="#13dc94" stop-opacity="0"/></radialGradient></defs><ellipse cx="600" cy="246" rx="410" ry="244" fill="url(#r)"/>'
for i in range(38):
    waves+=f'<path fill="none" stroke="url(#wave)" stroke-width=".85" opacity="{.32+.23*math.cos(i*.15)}" d="M-50 {215+i*5.2} C210 {30+i*10} 310 {490-i*3} 610 276 S940 {70+i*10} 1250 {243-i*2.3}"/>'
put('waves',svg(1920,864,'1200 540',waves))
(base.parent/'assets/sprites.z').write_bytes(zlib.compress(out,9))
print(len(paths),'icons')
