#ifndef EXI_PY_FFI_H
#define EXI_PY_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} ExiPyStr;

/**
 * Frees a ExiPyStr returned by exi FFI functions.
 */
void exi_py_str_free(ExiPyStr s);

/**
 * Returns a null-terminated pointer to the static exi version string.
 */
const char *exi_py_version(void);

/**
 * Returns a null-terminated pointer to the static exi module docstring.
 */
const char *exi_py_doc(void);

/**
 * Returns a null-terminated pointer to the static exi credits string.
 */
const char *exi_py_credits(void);

/**
 * Returns null-terminated pointers to the submodule docstrings.
 */
const char *exi_py_sax_doc(void);
const char *exi_py_dom_doc(void);
/**
 * Table-driven descriptor ABI
 */
typedef enum {
    EXI_PY_OK = 0,
    EXI_PY_ERR_TYPE = -1,
    EXI_PY_ERR_VALUE = -2,
    EXI_PY_ERR_KEY = -3,
    EXI_PY_ERR_INDEX = -4,
    EXI_PY_ERR_MEMORY = -5,
    EXI_PY_ERR_RUNTIME = -6,
    EXI_PY_ERR_ATTR = -7,
    EXI_PY_ERR_PY = -8,
    EXI_PY_ERR_SAX = -9,
    EXI_PY_ERR_SAX_NOT_RECOGNIZED = -10,
    EXI_PY_ERR_SAX_NOT_SUPPORTED = -11,
    EXI_PY_ERR_SAX_READER_NOT_AVAILABLE = -12
} ExiPyErr;

typedef enum {
    EXI_PY_VAL_NONE = 0,
    EXI_PY_VAL_BOOL = 1,
    EXI_PY_VAL_INT = 2,
    EXI_PY_VAL_STR = 3,
    EXI_PY_VAL_BYTES = 4,
    EXI_PY_VAL_OBJ = 5,
    EXI_PY_VAL_STREAM = 6,
    EXI_PY_VAL_PYOBJ = 7,
    EXI_PY_VAL_UNSET = 8
} ExiPyValTag;

typedef struct ExiPyTypeDef ExiPyTypeDef;
typedef struct ExiPyModuleDef ExiPyModuleDef;

typedef struct {
    ExiPyValTag tag;
    ptrdiff_t int_val;
    void *ptr;
    size_t len;
    size_t cap;
    const ExiPyTypeDef *type_def;
} ExiPyVal;

typedef struct {
    ExiPyErr err;
    const char *msg;
    ExiPyVal val;
} ExiPyResult;

typedef ExiPyResult (*ExiPyNewFn)(size_t argc, const ExiPyVal *argv);
typedef void (*ExiPyFreeFn)(void *handle);
typedef ExiPyResult (*ExiPyStrFn)(const void *handle);
typedef ptrdiff_t (*ExiPyLenFn)(const void *handle);
typedef ExiPyResult (*ExiPyContainsFn)(const void *handle, const ExiPyVal *key);
typedef ExiPyResult (*ExiPyGetItemFn)(const void *handle, const ExiPyVal *key);
typedef ExiPyResult (*ExiPySetItemFn)(void *handle, const ExiPyVal *key, const ExiPyVal *val);
typedef ExiPyResult (*ExiPyMethodFn)(void *handle, size_t argc, const ExiPyVal *argv);
typedef ExiPyResult (*ExiPyGetPropFn)(const void *handle);
typedef ExiPyResult (*ExiPySetPropFn)(void *handle, const ExiPyVal *val);

typedef struct {
    const char *name;
    const char *doc;
    ExiPyMethodFn func;
    const char *const *kw_names;
} ExiPyMethodDef;

typedef struct {
    const char *name;
    const char *doc;
    ExiPyGetPropFn get;
    ExiPySetPropFn set;
} ExiPyPropDef;

typedef struct {
    const char *name;
    ExiPyVal val;
} ExiPyConstDef;

struct ExiPyTypeDef {
    const char *name;
    const char *full_name;
    const char *doc;
    bool accepts_stream;
    ExiPyNewFn new_fn;
    ExiPyFreeFn free_fn;
    ExiPyStrFn str_fn;
    ExiPyLenFn len_fn;
    ExiPyContainsFn contains_fn;
    ExiPyGetItemFn getitem_fn;
    ExiPySetItemFn setitem_fn;
    const ExiPyMethodDef *methods;
    const ExiPyPropDef *props;
    const ExiPyTypeDef *base_type;
    bool is_exception;
    bool basetype;
    ExiPyMethodFn init_fn;
    const char *const *new_kw_names;
};

struct ExiPyModuleDef {
    const char *name;
    const char *full_name;
    const char *doc;
    const ExiPyMethodDef *methods;
    const ExiPyTypeDef *const *types;
    const ExiPyModuleDef *const *submodules;
    const ExiPyConstDef *constants;
};

typedef bool (*ExiPyDictIterFn)(void *ctx, const ExiPyVal *key, const ExiPyVal *val);

typedef struct {
    void *(*incref)(void *obj);
    void (*decref)(void *obj);
    ExiPyResult (*call_method)(void *obj, const char *name, size_t argc, const ExiPyVal *argv);
    ExiPyResult (*call_obj)(void *obj, size_t argc, const ExiPyVal *argv);
    bool (*has_attr)(void *obj, const char *name);
    ExiPyResult (*get_attr)(void *obj, const char *name);
    ExiPyResult (*set_attr)(void *obj, const char *name, const ExiPyVal *val);
    ExiPyResult (*new_dict)(void);
    ExiPyResult (*dict_set)(void *dict, const ExiPyVal *key, const ExiPyVal *val);
    ExiPyResult (*dict_foreach)(void *dict, ExiPyDictIterFn cb, void *ctx);
    ExiPyResult (*new_tuple2)(const ExiPyVal *a, const ExiPyVal *b);
    bool (*tuple2_parts)(void *obj, ExiPyVal *a, ExiPyVal *b);
    bool (*is_instance)(void *obj, const ExiPyTypeDef *type_def);
    ExiPyResult (*get_stdout)(void);
    ExiPyResult (*raise_obj)(void *obj);
    ExiPyResult (*new_exception)(const ExiPyTypeDef *type_def, size_t argc, const ExiPyVal *argv);
    bool (*as_bytes)(void *obj, ExiPyVal *out);
} ExiPyHostOps;

void exi_py_register_host_ops(const ExiPyHostOps *ops);

/**
 * Returns the root `exi` module descriptor.
 */
const ExiPyModuleDef *exi_py_root_module(void);

#ifdef __cplusplus
}
#endif

#endif /* EXI_PY_FFI_H */
