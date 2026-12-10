//! The object data query: a context's borrowed data pointer, NULL without one.

/// Return the stored data pointer, or NULL for no object; never dereference it.
pub fn object_data<T>(data: Option<*mut T>) -> *mut T {
    let _ = data;
    todo!("object data query")
}
