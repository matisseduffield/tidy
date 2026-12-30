//! Compiles shaders/egui.hlsl into the two files beside it, with the compiler that's part of Windows. Only after a change to it.
#[cfg(windows)]
fn main() {
    use std::{ffi::{CString, c_void}, ptr::{null, null_mut}};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(name: *const i8) -> *mut c_void;
        fn GetProcAddress(library: *mut c_void, name: *const i8) -> *mut c_void;
    }
    type Compile = unsafe extern "system" fn(*const u8, usize, *const i8, *const c_void, *const c_void, *const i8, *const i8, u32, u32, *mut *mut Blob, *mut *mut Blob) -> i32;
    #[repr(C)]
    struct Blob { does: *const [unsafe extern "system" fn(*mut Blob) -> *mut c_void; 5] }
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let text = std::fs::read(folder.join("egui.hlsl")).unwrap();
    unsafe {
        let library = LoadLibraryA(c"d3dcompiler_47.dll".as_ptr());
        let compile: Compile = std::mem::transmute(GetProcAddress(library, c"D3DCompile".as_ptr()));
        for (name, kind) in [("corner", "vs_4_0"), ("fill", "ps_4_0")] {
            let (main, kind) = (CString::new(name).unwrap(), CString::new(kind).unwrap());
            let (mut code, mut wrong) = (null_mut::<Blob>(), null_mut::<Blob>());
            // As small and quick as it can be.
            let went = compile(text.as_ptr(), text.len(), c"egui.hlsl".as_ptr(), null(), null(), main.as_ptr(), kind.as_ptr(), 1 << 15, 0, &mut code, &mut wrong);
            let read = |blob: *mut Blob| {
                let long: unsafe extern "system" fn(*mut Blob) -> usize = std::mem::transmute((*(*blob).does)[4]);
                std::slice::from_raw_parts((*(*blob).does)[3](blob).cast::<u8>(), long(blob)).to_vec()
            };
            assert!(went >= 0, "{}", String::from_utf8_lossy(&read(wrong)));
            let code = read(code);
            println!("{name}: {} bytes", code.len());
            std::fs::write(folder.join(name).with_extension("bin"), code).unwrap();
        }
    }
}

#[cfg(not(windows))]
fn main() {}
