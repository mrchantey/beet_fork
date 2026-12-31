//! C functions not provided by compiler-builtins
//!
//! Use this instead of linking to libc if you only need a handful of free functions

use core::ffi::{c_char, c_int, c_void};

// see core::ffi::c_size_t: currently, size_t is always usize
#[allow(non_camel_case_types)]
type c_size_t = usize;

extern "C" {
    // provided by `compiler-builtins`
    fn memcpy(dst: *mut c_void, src: *const c_void, n: c_size_t) -> *mut c_void;
}

/// # Safety
/// - `src` must be a valid C string (null terminated)
/// - `dst` must be large enough to hold `src`
#[no_mangle]
unsafe extern "C" fn strcpy(dst: *mut c_char, src: *const c_char) -> *mut c_char {
    // the null too
    memcpy(dst as *mut c_void, src as *const c_void, strlen(src) + 1) as *mut c_char
}

/// # Safety
/// `s` must be a valid C string (null terminated)
#[no_mangle]
unsafe extern "C" fn strchr(mut s: *const c_char, c: c_int) -> *mut c_char {
    loop {
        if *s == c as c_char {
            return s as *mut c_char;
        }
        if *s == 0 {
            return core::ptr::null_mut();
        }
        s = s.add(1);
    }
}

/// # Safety
/// `s` and `set` must be valid C strings (null terminated)
#[no_mangle]
unsafe extern "C" fn strspn(s: *const c_char, set: *const c_char) -> c_size_t {
    span(s, set, true)
}

/// # Safety
/// `s` and `set` must be valid C strings (null terminated)
#[no_mangle]
unsafe extern "C" fn strcspn(s: *const c_char, set: *const c_char) -> c_size_t {
    span(s, set, false)
}

/// How many characters `s` starts with that are in `set`, or that are not.
///
/// # Safety
/// `s` and `set` must be valid C strings (null terminated)
unsafe fn span(s: *const c_char, set: *const c_char, within: bool) -> c_size_t {
    let mut n = 0;
    while *s.add(n) != 0 && contains(set, *s.add(n)) == within {
        n += 1;
    }
    n
}

/// # Safety
/// `set` must be a valid C string (null terminated)
unsafe fn contains(mut set: *const c_char, c: c_char) -> bool {
    while *set != 0 {
        if *set == c {
            return true;
        }
        set = set.add(1);
    }
    false
}

/// # Safety
/// `s` must point to valid memory; `s` will be treated as a null terminated string
pub unsafe fn strlen(mut s: *const c_char) -> c_size_t {
    let mut n = 0;
    while *s != 0 {
        s = s.add(1);
        n += 1;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stubs_match_c() {
        unsafe {
            let mut copy = [b'x' as c_char; 4];
            strcpy(copy.as_mut_ptr(), c"ab".as_ptr());
            assert_eq!(copy, [b'a', b'b', 0, b'x'].map(|c| c as c_char));

            let path = c"dir/file".as_ptr();
            assert_eq!(strchr(path, b'/' as c_int), path.add(3) as *mut c_char);
            assert_eq!(strchr(path, 0), path.add(8) as *mut c_char);
            assert!(strchr(path, b'z' as c_int).is_null());

            assert_eq!(strspn(c"//a/".as_ptr(), c"/".as_ptr()), 2);
            assert_eq!(strspn(c"".as_ptr(), c"/".as_ptr()), 0);
            assert_eq!(strcspn(path, c"/".as_ptr()), 3);
            assert_eq!(strcspn(c"file".as_ptr(), c"/".as_ptr()), 4);
        }
    }
}
