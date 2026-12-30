// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The few functions of the driver that are needed, found at run time. Nothing is linked: without a card, or without its driver, `Api::load` gives an error.

use std::ffi::{CStr, CString, c_char, c_int, c_uchar, c_uint, c_void};

pub type Any = *mut c_void;
pub type Address = u64;

unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> Any;
    fn dlsym(library: Any, name: *const c_char) -> Any;
}
const RTLD_NOW: c_int = 2;

pub const NOT_READY: c_int = 600;
pub const SCHED_BLOCKING_SYNC: c_uint = 4;
pub const EVENT_DISABLE_TIMING: c_uint = 2;
pub const JIT_ERROR_LOG: c_int = 5;
pub const JIT_ERROR_LOG_SIZE: c_int = 6;

macro_rules! functions {
    ($($name:ident = $symbol:literal ($($kind:ty),*);)*) => {
        #[derive(Clone, Copy)]
        pub struct Api {
            $(pub $name: unsafe extern "C" fn($($kind),*) -> c_int,)*
        }
        impl Api {
            pub fn load() -> Result<Self, String> {
                let library = ["/usr/lib/wsl/lib/libcuda.so.1", "libcuda.so.1", "libcuda.so"]
                    .iter()
                    .map(|name| unsafe { dlopen(CString::new(*name).unwrap().as_ptr(), RTLD_NOW) })
                    .find(|library| !library.is_null())
                    .ok_or("no driver of a CUDA card (libcuda.so.1)")?;
                Ok(Self {
                    $($name: {
                        let at = unsafe { dlsym(library, concat!($symbol, "\0").as_ptr().cast()) };
                        if at.is_null() {
                            return Err(concat!("libcuda has no ", $symbol).into());
                        }
                        unsafe { std::mem::transmute::<Any, unsafe extern "C" fn($($kind),*) -> c_int>(at) }
                    },)*
                })
            }
        }
    };
}

functions! {
    init = "cuInit"(c_uint);
    error_name = "cuGetErrorName"(c_int, *mut *const c_char);
    device = "cuDeviceGet"(*mut c_int, c_int);
    device_name = "cuDeviceGetName"(*mut c_char, c_int, c_int);
    context = "cuCtxCreate_v2"(*mut Any, c_uint, c_int);
    context_end = "cuCtxDestroy_v2"(Any);
    context_use = "cuCtxSetCurrent"(Any);
    module = "cuModuleLoadDataEx"(*mut Any, *const c_void, c_uint, *mut c_int, *mut Any);
    function = "cuModuleGetFunction"(*mut Any, Any, *const c_char);
    attribute = "cuFuncGetAttribute"(*mut c_int, c_int, Any);
    take = "cuMemAlloc_v2"(*mut Address, usize);
    give_back = "cuMemFree_v2"(Address);
    take_pinned = "cuMemHostAlloc"(*mut Any, usize, c_uint);
    give_back_pinned = "cuMemFreeHost"(Any);
    to_card = "cuMemcpyHtoDAsync_v2"(Address, *const c_void, usize, Any);
    clear = "cuMemsetD8Async"(Address, c_uchar, usize, Any);
    from_card = "cuMemcpyDtoHAsync_v2"(*mut c_void, Address, usize, Any);
    stream = "cuStreamCreate"(*mut Any, c_uint);
    stream_ready = "cuStreamQuery"(Any);
    stream_wait = "cuStreamSynchronize"(Any);
    event = "cuEventCreate"(*mut Any, c_uint);
    event_put = "cuEventRecord"(Any, Any);
    event_ready = "cuEventQuery"(Any);
    launch = "cuLaunchKernel"(Any, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, Any, *mut Any, *mut Any);
}

impl Api {
    /// The result of a call as an error with the name that the driver has for it.
    pub fn check(&self, what: &str, code: c_int) -> Result<(), String> {
        if code == 0 {
            return Ok(());
        }
        let mut name = std::ptr::null();
        unsafe { (self.error_name)(code, &mut name) };
        let name = if name.is_null() { "?".into() } else { unsafe { CStr::from_ptr(name) }.to_string_lossy() };
        Err(format!("{what}: {name} ({code})"))
    }
}
