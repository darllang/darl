/*
 * darl.c: passes R strings to the darl C library and back, through .Call.
 *
 * The three prototypes repeat bindings/c/darl.h, which lies outside this
 * package, as the Go binding's cgo preamble does.
 */

#include <R.h>
#include <R_ext/Rdynload.h>
#include <Rinternals.h>

char *darl_load(const char *request);
void darl_free(char *result);
const char *darl_version(void);

/* Carries out the JSON request, a single string, and returns the JSON
 * result as a single string. Copying the result into R raises only when R
 * runs out of memory, and the result leaks only then. */
static SEXP darl_r_load(SEXP request) {
  if (!isString(request) || XLENGTH(request) != 1 ||
      STRING_ELT(request, 0) == NA_STRING) {
    error("darl: the request must be a single string");
  }
  char *raw = darl_load(translateCharUTF8(STRING_ELT(request, 0)));
  SEXP result = PROTECT(ScalarString(mkCharCE(raw, CE_UTF8)));
  darl_free(raw);
  UNPROTECT(1);
  return result;
}

static SEXP darl_r_version(void) {
  return ScalarString(mkCharCE(darl_version(), CE_UTF8));
}

static const R_CallMethodDef CALL_METHODS[] = {
    {"darl_r_load", (DL_FUNC)&darl_r_load, 1},
    {"darl_r_version", (DL_FUNC)&darl_r_version, 0},
    {NULL, NULL, 0},
};

void R_init_darl(DllInfo *info) {
  R_registerRoutines(info, NULL, CALL_METHODS, NULL, NULL);
  R_useDynamicSymbols(info, FALSE);
}
