#[unsafe(no_mangle)]
pub unsafe extern "C" fn oup_call(
    request: *const std::ffi::c_char,
    out: *mut bridge_core::OupOutput,
    err: *mut *mut std::ffi::c_char,
) -> std::ffi::c_int {
    bridge_core::dispatch(bridge_core::Engine::Sv2, request, out, err)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn oup_set_resources(path: *const std::ffi::c_char) {
    bridge_core::oup_set_resources(path)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn oup_free_output(out: *mut bridge_core::OupOutput) {
    bridge_core::free_output(out);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn oup_free_string(ptr: *mut std::ffi::c_char) {
    bridge_core::free_string(ptr);
}
