#define Py_LIMITED_API 0x030a0000
#include <Python.h>
#include <stddef.h>

extern int carrot_bytes_reverse(const unsigned char *, size_t, unsigned char **, size_t *);
extern void carrot_bytes_free(unsigned char *);

static PyObject *reverse(PyObject *self, PyObject *argument) {
    (void)self;
    char *source = NULL;
    Py_ssize_t count = 0;
    if (PyBytes_AsStringAndSize(argument, &source, &count) < 0) return NULL;
    unsigned char *output = NULL;
    size_t length = 0;
    int status = carrot_bytes_reverse((const unsigned char *)source, (size_t)count, &output, &length);
    if (status == 1) {
        PyErr_SetString(PyExc_ValueError, "Carrot accepts at most 1 MiB per call");
        return NULL;
    }
    if (status == 2) return PyErr_NoMemory();
    if (status != 0) {
        PyErr_SetString(PyExc_RuntimeError, "unexpected Carrot status");
        return NULL;
    }
    PyObject *value = PyBytes_FromStringAndSize((const char *)output, (Py_ssize_t)length);
    carrot_bytes_free(output);
    return value;
}

static PyMethodDef methods[] = {
    {"reverse", reverse, METH_O, "Reverse a bytes value using Carrot."},
    {NULL, NULL, 0, NULL},
};
static struct PyModuleDef module = {
    PyModuleDef_HEAD_INIT, "carrot_bytes", NULL, -1, methods, NULL, NULL, NULL, NULL,
};
PyMODINIT_FUNC PyInit_carrot_bytes(void) { return PyModule_Create(&module); }
