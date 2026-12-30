"""Resolve a unique temporary extension through the Windows Shell, never touch existing associations."""
import winreg as reg, uuid, ctypes as c,sys,shutil
from pathlib import Path
from PIL import Image
def guid(s):return uuid.UUID(s).bytes_le
P=c.c_void_p
def fn(obj,idx,*args):
    table=c.cast(obj,c.POINTER(c.POINTER(P))).contents
    return c.WINFUNCTYPE(c.c_long,P,*args)(table[idx])
def ok(n):
    if n<0:raise OSError(hex(n&0xffffffff))
cls='{B6178600-33E1-43FB-A747-ED054590AD1F}'
ext='.gpcheck'+uuid.uuid4().hex
handler='{E357FCCD-A995-4576-B01F-234630154E96}'
dll=Path(sys.argv[1]).resolve()
video=Path(sys.argv[2]).resolve()
file=video.with_suffix(ext)
shell=c.windll.shell32
c.windll.ole32.CoInitialize(None)
created=[]
def create(path):
    key=reg.CreateKey(reg.HKEY_CURRENT_USER,'Software\\Classes\\'+path)
    created.append('Software\\Classes\\'+path)
    return key
try:
    try:
        reg.OpenKey(reg.HKEY_CLASSES_ROOT,'CLSID\\'+cls)
    except FileNotFoundError:pass
    else:raise RuntimeError('Existing COM class, aborting test.')
    create('CLSID\\'+cls).Close()
    with create('CLSID\\'+cls+'\\InprocServer32') as k:
        reg.SetValueEx(k,'',0,reg.REG_SZ,str(dll))
        reg.SetValueEx(k,'ThreadingModel',0,reg.REG_SZ,'Apartment')
    create(ext).Close()
    create(ext+'\\shellex').Close()
    with create(ext+'\\shellex\\'+handler) as k:
        reg.SetValueEx(k,'',0,reg.REG_SZ,cls)
    shutil.copyfile(video,file)
    shell.SHChangeNotify(0x08000000,0,None,None)
    obj=P()
    ok(shell.SHCreateItemFromParsingName(str(file),None,guid('BCC18B79-BA16-442F-80C4-8A59C30C463B'),c.byref(obj)))
    bmp=P()
    ok(fn(obj,3,c.c_uint64,c.c_uint32,P)(obj,256|(256<<32),8,c.byref(bmp)))
    print("Shell thumbnail only",bmp.value)
    assert bmp.value
    c.windll.gdi32.DeleteObject(bmp)
    fn(obj,2)(obj)
finally:
    file.unlink(missing_ok=True)
    for k in reversed(created):reg.DeleteKey(reg.HKEY_CURRENT_USER,k)
    shell.SHChangeNotify(0x08000000,0,None,None)
    c.windll.ole32.CoUninitialize()
