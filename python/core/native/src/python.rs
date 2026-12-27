//! The Python objects that the classes take, call and raise: buffers that
//! objects export, the pure-Python runtime's errors and conversions, and the
//! standard library's `struct` and `array`.

use std::ffi::c_int;

use pyo3::exceptions::{PyBufferError, PyTypeError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyDict, PyString, PyType};
use pyo3::{IntoPyObjectExt, ffi};

/// The Python objects that the classes use, imported once when first used:
/// the pure-Python runtime's error and conversions, and the standard
/// library's `struct` and `array`, whose conversions the classes share with
/// it
pub struct Objects {
    /// `tafla.errors.DecodeError`
    pub decode_error: Py<PyType>,
    /// `DecodeError.out_of_range`
    pub out_of_range: Py<PyAny>,
    /// `tafla.errors.BuildError`
    pub build_error: Py<PyType>,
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
    pub float16: Py<PyAny>,
    pub float32: Py<PyAny>,
}

static OBJECTS: PyOnceLock<Objects> = PyOnceLock::new();

pub fn objects(py: Python<'_>) -> PyResult<&Objects> {
    OBJECTS.get(py).map_or_else(|| init_objects(py), Ok)
}

#[cold]
fn init_objects(py: Python<'_>) -> PyResult<&Objects> {
    // `tafla` loads this module for `TableBuilder` alone, so it may not be
    // loaded yet, and importing it runs Python code. That may include a
    // signal handler or a finalizer that calls `objects()` too, which would
    // wait forever for the cell if this thread were initializing it.
    py.import("tafla.elements")?;

    OBJECTS.get_or_try_init(py, || {
        let errors = py.import("tafla.errors")?;
        let decode_error = errors.getattr("DecodeError")?.cast_into::<PyType>()?;
        let build_error = errors.getattr("BuildError")?.cast_into::<PyType>()?;
        let structs = py.import("tafla.structs")?;
        let elements = py.import("tafla.elements")?;
        let array = py.import("array")?.getattr("array")?;
        let zero_offset = array.call1(("Q", [0]))?;

        Ok::<_, PyErr>(Objects {
            out_of_range: decode_error.getattr("out_of_range")?.unbind(),
            decode_error: decode_error.unbind(),
            build_error: build_error.unbind(),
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
/// leaves the `available` bytes, which `DecodeError.out_of_range()` builds
#[cold]
pub fn out_of_range<'py>(
    py: Python<'py>,
    position: impl IntoPyObject<'py>,
    byte_length: impl IntoPyObject<'py>,
    available: usize,
) -> PyErr {
    let build = || -> PyResult<PyErr> {
        let arguments = (
            position.into_bound_py_any(py)?,
            byte_length.into_bound_py_any(py)?,
            available,
        );
        let error = objects(py)?.out_of_range.bind(py).call1(arguments)?;
        Ok(PyErr::from_value(error))
    };

    build().unwrap_or_else(|error| error)
}

/// The error that the factory `factory` of the pure-Python runtime's
/// `class` builds from the keyword arguments that `arguments` sets, so that
/// both runtimes raise errors of the same class, kind and numbers
#[cold]
fn error_from<'py>(
    py: Python<'py>,
    class: fn(&Objects) -> &Py<PyType>,
    factory: &str,
    arguments: impl FnOnce(&Bound<'py, PyDict>) -> PyResult<()>,
) -> PyErr {
    let build = || -> PyResult<PyErr> {
        let keywords = PyDict::new(py);
        arguments(&keywords)?;
        let class = class(objects(py)?).bind(py);
        let error = class.getattr(factory)?.call((), Some(&keywords))?;
        Ok(PyErr::from_value(error))
    };

    build().unwrap_or_else(|error| error)
}

/// The `BuildError` that the factory `factory` of `BuildError` builds from
/// the keyword arguments that `arguments` sets
#[cold]
pub fn build_error_from<'py>(
    py: Python<'py>,
    factory: &str,
    arguments: impl FnOnce(&Bound<'py, PyDict>) -> PyResult<()>,
) -> PyErr {
    error_from(py, |objects| &objects.build_error, factory, arguments)
}

/// The `DecodeError` of a string that isn't valid UTF-8, whose length lies
/// at `position`, or of a string of a vector of strings that starts there
#[cold]
pub fn invalid_utf8(py: Python<'_>, position: usize) -> PyErr {
    error_from(
        py,
        |objects| &objects.decode_error,
        "invalid_utf8",
        |keywords| keywords.set_item("position", position),
    )
}

/// The `DecodeError` of a vector item that starts at `position` and ends
/// before it, at `end`
#[cold]
pub fn item_ends_before_start(py: Python<'_>, position: usize, end: usize) -> PyErr {
    error_from(
        py,
        |objects| &objects.decode_error,
        "item_ends_before_start",
        |keywords| {
            keywords.set_item("position", position)?;
            keywords.set_item("end", end)
        },
    )
}

/// The `DecodeError` of a core read that failed, of the kind and numbers of
/// the Rust runtime's error
#[cold]
pub fn core_error(py: Python<'_>, error: &tafla::DecodeError) -> PyErr {
    match *error {
        tafla::DecodeError::OutOfRange {
            position,
            byte_length,
            available,
        } => out_of_range(py, position, byte_length, available),
        tafla::DecodeError::InvalidUtf8 { position, .. } => invalid_utf8(py, position),
        tafla::DecodeError::ItemEndsBeforeStart { start, end } => {
            item_ends_before_start(py, start, end)
        }
        // Versions, which the classes don't check, and which the code that
        // tafla-gen generates raises errors of from their messages
        _ => decode_error(py, error.to_string()),
    }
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
