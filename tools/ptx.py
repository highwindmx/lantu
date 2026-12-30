"""Optional rebuild of the checked-in PTX source with CUDA Toolkit NVRTC 12.8."""
import ctypes as c,sys
from pathlib import Path
builtins=c.WinDLL(str(Path(sys.argv[1]).resolve().with_name("nvrtc-builtins64_128.dll")))
lib=c.WinDLL(str(Path(sys.argv[1]).resolve()))
prog=c.c_void_p()
src=Path("native/convert.cu").read_bytes()
assert lib.nvrtcCreateProgram(c.byref(prog),src,b'convert.cu',0,None,None)==0
options=(c.c_char_p*2)(b'--gpu-architecture=compute_89',b'--std=c++17')
rc=lib.nvrtcCompileProgram(prog,2,options)
size=c.c_size_t()
lib.nvrtcGetProgramLogSize(prog,c.byref(size))
log=c.create_string_buffer(size.value)
lib.nvrtcGetProgramLog(prog,log)
print(log.value.decode())
assert not rc
assert lib.nvrtcGetPTXSize(prog,c.byref(size))==0
ptx=c.create_string_buffer(size.value)
assert lib.nvrtcGetPTX(prog,ptx)==0
Path("native/convert.ptx").write_bytes(ptx.value)
lib.nvrtcDestroyProgram(c.byref(prog))


