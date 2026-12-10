/*
 * darl_stubs.c: passes OCaml strings to the darl C library and back.
 *
 * The three prototypes repeat bindings/c/darl.h, which lies outside this
 * dune project, as the Go binding's cgo preamble does.
 */

#define CAML_NAME_SPACE
#include <caml/alloc.h>
#include <caml/memory.h>
#include <caml/mlvalues.h>

char *darl_load(const char *request);
void darl_free(char *result);
const char *darl_version(void);

/* Carries out the JSON request and returns the JSON result. darl_load
 * allocates nothing on the OCaml heap, so the request stays in place for
 * the call. */
value darl_ocaml_load(value request) {
  CAMLparam1(request);
  CAMLlocal1(result);
  char *raw = darl_load(String_val(request));
  result = caml_copy_string(raw);
  darl_free(raw);
  CAMLreturn(result);
}

value darl_ocaml_version(value unit) {
  CAMLparam1(unit);
  CAMLreturn(caml_copy_string(darl_version()));
}
