//! The little runtime we need without the Rust standard library.

use core::alloc::{GlobalAlloc, Layout};
use core::ffi::c_void;
use windows_sys::Win32::System::Memory::{GetProcessHeap, HeapAlloc, HeapFree, HeapReAlloc, HEAP_ZERO_MEMORY};
use windows_sys::Win32::System::Threading::ExitProcess;

struct Heap;

// The Windows heap aligns to 16 bytes, which covers every type this program allocates.
unsafe impl GlobalAlloc for Heap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HeapAlloc(GetProcessHeap(), 0, layout.size()) as *mut u8
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, layout.size()) as *mut u8
    }
    unsafe fn dealloc(&self, ptr: *mut u8, _: Layout) {
        HeapFree(GetProcessHeap(), 0, ptr as *const c_void);
    }
    unsafe fn realloc(&self, ptr: *mut u8, _: Layout, new_size: usize) -> *mut u8 {
        HeapReAlloc(GetProcessHeap(), 0, ptr as *const c_void, new_size) as *mut u8
    }
}

#[global_allocator]
static HEAP: Heap = Heap;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { ExitProcess(101) }
}

#[no_mangle]
pub static _fltused: i32 = 0;

// No C runtime at all: memcpy, memset, memcmp, strlen and __chkstk are
// exports of ntdll, which every process has loaded anyway.
// The SDK's ntdll.lib omits them, so an import library is generated here.
#[allow(dead_code)]
mod ntdll {
    use core::ffi::{c_char, c_void};
    #[link(name = "ntdll", kind = "raw-dylib")]
    extern "C" {
        pub fn memcpy(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void;
        pub fn memmove(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void;
        pub fn memset(d: *mut c_void, c: i32, n: usize) -> *mut c_void;
        pub fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> i32;
        pub fn strlen(s: *const c_char) -> usize;
        pub fn wcslen(s: *const u16) -> usize;
        pub fn __chkstk();
    }
}

/// Referenced by the precompiled `core`; never called because panics abort.
#[no_mangle]
pub extern "C" fn __CxxFrameHandler3() -> i32 {
    1
}
