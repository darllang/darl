/*
 * darl.h: the C API for Darl, a typed configuration language.
 *
 * One call loads a configuration and checks it against its schema. The
 * request and the result are JSON text, so this header never changes when
 * the request gains an option. See bindings/README.md for both formats.
 *
 * Link with -ldarl (libdarl.so, libdarl.dylib, darl.dll, or libdarl.a).
 */

#ifndef DARL_H
#define DARL_H

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Carries out the JSON request and returns the JSON result, never NULL:
 *
 *   {"ok": true, "value": ..., "warnings": [...]}
 *   {"ok": false, "error": "...", "diagnostics": [...]}
 *
 * The request is NUL-terminated UTF-8, such as
 * {"config": {"path": "app.toml"}, "schema": {"path": "app.schema.darl"}}.
 * Free the result with darl_free.
 */
char *darl_load(const char *request);

/* Frees a result darl_load returned. NULL is ignored. */
void darl_free(char *result);

/* This library's version, such as "0.0.1". Static: do not free it. */
const char *darl_version(void);

#ifdef __cplusplus
}
#endif

#endif /* DARL_H */
