"""Exercise the COM server directly, without registering it on the test machine."""
import sys,uuid,ctypes as c
from pathlib import Path
from PIL import Image
P=c.c_void_p
def guid(s):
    return uuid.UUID(s).bytes_le
def fn(obj,idx,*args):
    table=c.cast(obj,c.POINTER(c.POINTER(P))).contents
    return c.WINFUNCTYPE(c.c_long,P,*args)(table[idx])
def ok(code):
    if code<0: raise OSError(hex(code&0xffffffff))
def release(obj):fn(obj,2)(obj)
c.windll.ole32.CoInitialize(None)
dll=c.WinDLL(str(Path(sys.argv[1]).resolve()))
factory=P()
ok(dll.DllGetClassObject(guid('B6178600-33E1-43FB-A747-ED054590AD1F'),guid('00000001-0000-0000-C000-000000000046'),c.byref(factory)))
for file in sys.argv[2:]:
    thumb,init,stream,h=P(),P(),P(),P()
    ok(fn(factory,3,P,P,P)(factory,None,guid('E357FCCD-A995-4576-B01F-234630154E96'),c.byref(thumb)))
    ok(fn(thumb,0,P,P)(thumb,guid('B824B49D-22AC-4161-AC8A-9916E8FA3F7F'),c.byref(init)))
    ok(c.windll.shlwapi.SHCreateStreamOnFileEx(str(Path(file).resolve()),0x40,0,0,None,c.byref(stream)))
    ok(fn(init,3,P,c.c_uint)(init,stream,0))
    flag=c.c_uint()
    ok(fn(thumb,3,c.c_uint,P,P)(thumb,256,c.byref(h),c.byref(flag)))
    class Bitmap(c.Structure):
        _fields_=[('kind',c.c_long),('width',c.c_long),('height',c.c_long),('stride',c.c_long),('planes',c.c_short),('bpp',c.c_short),('bits',P)]
    bmp=Bitmap()
    assert c.windll.gdi32.GetObjectW(h,c.sizeof(bmp),c.byref(bmp))
    frame=Image.frombytes('RGB',(bmp.width,bmp.height),c.string_at(bmp.bits,bmp.stride*bmp.height),'raw','BGRX')
    print(file,frame.size,frame.getextrema(),flush=True)
    assert frame.getextrema()[0][1]>80
    frame.save(file+'.thumb.png')
    c.windll.gdi32.DeleteObject(h)
    for obj in (init,thumb,stream):release(obj)
release(factory)
c.windll.ole32.CoUninitialize()
