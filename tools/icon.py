import resvg_py,io
from PIL import Image
img=Image.open(io.BytesIO(resvg_py.svg_to_bytes(svg_path="assets/player.svg",width=1024,height=1024)))
img.resize((256,256),Image.Resampling.LANCZOS).save("assets/app.png")
img.save("assets/app.ico",sizes=[(x,x) for x in (16,20,24,32,40,48,64,96,128,256)])
