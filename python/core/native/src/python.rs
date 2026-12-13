//! The Python objects that the classes take, call and raise: buffers that
//! objects export, the pure-Python runtime's errors and conversions, and the
//! standard library's `struct` and `array`.

use std::ffi::c_int;
use std::fmt::Display;

use pyo3::exceptions::{PyBufferError, PyTypeError};
use pyo3::ffi;
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyString, PyType};

use crate::values::Kind;

/// The Python objects that the classes use, imported once when first used:
/// the pure-Python runtime's error and conversions, and the standard
/// library's `struct` and `array`, whose conversions the classes share with
/// it
pub struct Objects {
    /// `tafla.errors.DecodeError`
    pub decode_error: Py<PyType>,
    /// `tafla.elements.as_elements`, which converts what isn't a buffer of
    /// an array's element type
    pub as_elements: Py<PyAny>,
    /// `tafla.elements.as_float16_elements`, which converts what isn't a
    /// buffer of float16s, rounding each value
    pub as_float16_elements: Py<PyAny>,
    /// `tafla.elements.bool_bytes`, which converts what isn't a list or
    /// tuple of bools to the bytes of an array of them
    pub bool_bytes: Py<PyAny>,
    /// `array.array`
    pub array: Py<PyAny>,
    /// `array("Q", [0])`, which `get_vector_offsets()` repeats
    pub zero_offset: Py<PyAny>,
    /// `struct.error`
    pub struct_error: Py<PyType>,
    /// `tafla.structs`' `Struct` of float16s and of float32s, which convert
    /// the NaNs whose bits `struct` decides by its version
    float16: Py<PyAny>,
    float32: Py<PyAny>,
}

impl Objects {
    /// The `struct.Struct` of `kind`, a float16 or float32
    pub fn struct_of<'py>(&self, py: Python<'py>, kind: Kind) -> &Bound<'py, PyAny> {
        match kind {
            Kind::F16 => self.float16.bind(py),
            _ => self.float32.bind(py),
        }
    }
}

static OBJECTS: PyOnceLock<Objects> = PyOnceLock::new();

pub fn objects(py: Python<'_>) -> PyResult<&Objects> {
    OBJECTS.get_or_try_init(py, || {
        let errors = py.import("tafla.errors")?;
        let structs = py.import("tafla.structs")?;
        let elements = py.import("tafla.elements")?;
        let array = py.import("array")?.getattr("array")?;
        let zero_offset = array.call1(("Q", [0]))?;

        Ok::<_, PyErr>(Objects {
            decode_error: errors
                .getattr("DecodeError")?
                .cast_into::<PyType>()?
                .unbind(),
            as_elements: elements.getattr("as_elements")?.unbind(),
            as_float16_elements: elements.getattr("as_float16_elements")?.unbind(),
            bool_bytes: elements.getattr("bool_bytes")?.unbind(),
            zero_offset: zero_offset.unbind(),
            array: array.unbind(),
            struct_error: py
                .import("struct")?
                .getattr("error")?
                .cast_into::<PyType>()?
                .unbind(),
            float16: structs.getattr("float16")?.unbind(),
            float32: structs.getattr("float32")?.unbind(),
        })
    })
}

/// A `DecodeError` with `message`
#[cold]
pub fn decode_error(py: Python<'_>, message: String) -> PyErr {
    match objects(py) {
        Ok(objects) => PyErr::from_type(objects.decode_error.bind(py).clone(), message),
        Err(error) => error,
    }
}

/// The `DecodeError` of a read of `byte_length` bytes at `position` that
/// leaves the `available` bytes, worded as `DecodeError.out_of_range()`
/// words it
#[cold]
pub fn out_of_range(
    py: Python<'_>,
    position: impl Display,
    byte_length: impl Display,
    available: usize,
) -> PyErr {
    decode_error(
        py,
        format!(
            "Read exceeds the supplied buffer: {byte_length} bytes at {position} of {available}"
        ),
    )
}

/// The `DecodeError` of a core read that failed, which the Rust runtime
/// words as the pure-Python runtime does
#[cold]
pub fn core_error(py: Python<'_>, error: &tafla::DecodeError) -> PyErr {
    decode_error(py, error.to_string())
}

/// The error of bytes that aren't C-contiguous, such as a slice with a step,
/// as the pure-Python runtime raises it
#[cold]
pub fn not_contiguous() -> PyErr {
    PyTypeError::new_err(
        "Can't view the bytes of a buffer that isn't C-contiguous, such as a slice with a step",
    )
}

/// Calls `f` with the buffer that `object` exports for `flags`, and releases
/// it after. The buffer stays in this frame, since an exporter may point its
/// shape at its own length within it.
#[inline]
pub fn with_buffer<R>(
    object: &Bound<'_, PyAny>,
    flags: c_int,
    f: impl FnOnce(&ffi::Py_buffer) -> PyResult<R>,
) -> PyResult<R> {
    let mut view = std::mem::MaybeUninit::<ffi::Py_buffer>::uninit();
    if unsafe { ffi::PyObject_GetBuffer(object.as_ptr(), view.as_mut_ptr(), flags) } != 0 {
        return Err(PyErr::fetch(object.py()));
    }
    let mut view = unsafe { view.assume_init() };

    let result = f(&view);
    unsafe { ffi::PyBuffer_Release(&raw mut view) };

    result
}

/// Calls `f` with the bytes of a C-contiguous buffer, which raises
/// `TypeError` for one that isn't, as appending it to a `bytearray` does
#[inline]
pub fn with_bytes<R>(
    object: &Bound<'_, PyAny>,
    f: impl FnOnce(&[u8]) -> PyResult<R>,
) -> PyResult<R> {
    let mut view = std::mem::MaybeUninit::<ffi::Py_buffer>::uninit();
    if unsafe { ffi::PyObject_GetBuffer(object.as_ptr(), view.as_mut_ptr(), ffi::PyBUF_SIMPLE) }
        != 0
    {
        return Err(contiguous_error(object.py(), PyErr::fetch(object.py())));
    }
    let mut view = unsafe { view.assume_init() };

    let result = f(unsafe { buffer_bytes(&view) });
    unsafe { ffi::PyBuffer_Release(&raw mut view) };

    result
}

/// `error`, as `TypeError` if it's the `BufferError` of a buffer that isn't
/// C-contiguous
#[cold]
pub fn contiguous_error(py: Python<'_>, error: PyErr) -> PyErr {
    if error.is_instance_of::<PyBufferError>(py) {
        return not_contiguous();
    }
    error
}

/// The bytes of a buffer, which must stay held while they're used
///
/// # Safety
///
/// `view` must be a buffer that an exporter filled and hasn't released.
#[inline]
pub unsafe fn buffer_bytes(view: &ffi::Py_buffer) -> &[u8] {
    let length = usize::try_from(view.len).unwrap_or(0);
    if length == 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(view.buf.cast::<u8>(), length) }
}

/// The UTF-8 of a string, which `CPython` keeps with it: an ASCII string's own
/// characters, and a copy that it caches for any other. Raises
/// `UnicodeEncodeError` for a lone surrogate, as `str.encode()` does.
#[inline]
pub fn utf8<'a>(string: &'a Bound<'_, PyString>) -> PyResult<&'a [u8]> {
    let mut length: ffi::Py_ssize_t = 0;
    let data = unsafe { ffi::PyUnicode_AsUTF8AndSize(string.as_ptr(), &raw mut length) };
    if data.is_null() {
        return Err(PyErr::fetch(string.py()));
    }

    let length = usize::try_from(length).unwrap_or(0);
    Ok(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) })
}
