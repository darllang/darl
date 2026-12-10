/*
 * Loads a configuration given as text and prints the result, then checks
 * that a bad value is reported. Exits with failure if either goes wrong,
 * so `make bindings-test` runs it as the C binding's test.
 */

#include <stdio.h>
#include <string.h>

#include "darl.h"

static const char *GOOD_REQUEST =
    "{\"config\": {\"text\": \"port = 8080\", \"format\": \"toml\"},"
    " \"schema\": {\"text\": \"port: Int where 1 <= it <= 65535\\n"
    "mode: enum { fast, safe } = safe\\n\"}}";

static const char *BAD_REQUEST =
    "{\"config\": {\"text\": \"port = 70000\", \"format\": \"toml\"},"
    " \"schema\": {\"text\": \"port: Int where 1 <= it <= 65535\\n\"}}";

/* Whether darl_load's result for request contains expected. */
static int result_contains(const char *request, const char *expected) {
    char *result = darl_load(request);
    int found = strstr(result, expected) != NULL;
    printf("%s\n", result);
    darl_free(result);
    return found;
}

int main(void) {
    printf("darl %s\n", darl_version());
    if (!result_contains(GOOD_REQUEST, "\"value\":{\"port\":8080,\"mode\":\"safe\"}")) {
        fprintf(stderr, "example: the good configuration did not load\n");
        return 1;
    }
    if (!result_contains(BAD_REQUEST, "\"code\":\"DRL2001\"")) {
        fprintf(stderr, "example: the bad value was not reported\n");
        return 1;
    }
    return 0;
}
