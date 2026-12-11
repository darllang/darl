# darl loads configurations written in Darl, JSON, TOML, YAML, or KDL,
# checks them against a Darl schema, and returns them as R lists with
# defaults filled in. It calls the darl C library, linked as -ldarl.
#
#   config <- darl_load_file("app.toml", schema = "app.schema.darl")
#   config$port

#' Load the configuration file at `path`.
#'
#' The schema is the file at `schema`, or `schema_text` named
#' `schema_name`, or else the configuration's `#:schema` line. `bindings`
#' is a named list filling `${NAME}` holes, `env = TRUE` reads the
#' environment variables the schema claims, and `template = TRUE` reads
#' `${...}` in JSON, TOML, YAML, and KDL strings as holes. `on_warning` is
#' called with each warning diagnostic. A refused configuration signals a
#' condition of class `darl_error` whose `diagnostics` holds each
#' diagnostic as a list.
#' @export
darl_load_file <- function(path, schema = NULL, schema_text = NULL,
                           schema_name = NULL, bindings = NULL, env = FALSE,
                           template = FALSE, on_warning = NULL) {
  darl_request(list(path = path.expand(path)), schema, schema_text,
               schema_name, bindings, env, template, on_warning)
}

#' Load a configuration held as `text`, in `format`: "darl", "json",
#' "toml", "yaml", or "kdl"; `name` is what diagnostics show for it. The
#' other arguments are those of [darl_load_file()].
#' @export
darl_load_text <- function(text, format = NULL, name = NULL, schema = NULL,
                           schema_text = NULL, schema_name = NULL,
                           bindings = NULL, env = FALSE, template = FALSE,
                           on_warning = NULL) {
  config <- compact(list(text = text, format = format, name = name))
  darl_request(config, schema, schema_text, schema_name, bindings, env,
               template, on_warning)
}

#' The darl library's version, such as "0.1.0".
#' @export
darl_version <- function() {
  .Call(darl_r_version)
}

darl_request <- function(config, schema, schema_text, schema_name, bindings,
                         env, template, on_warning) {
  body <- list(config = config)
  if (!is.null(schema)) {
    body$schema <- list(path = path.expand(schema))
  } else if (!is.null(schema_text)) {
    body$schema <- compact(list(text = schema_text, name = schema_name))
  }
  if (length(bindings) > 0) body$bindings <- bindings
  if (isTRUE(env)) body$env <- TRUE
  if (isTRUE(template)) body$template <- TRUE
  request <- jsonlite::toJSON(body, auto_unbox = TRUE, null = "null",
                              digits = NA)
  result <- jsonlite::fromJSON(.Call(darl_r_load, as.character(request)),
                               simplifyVector = FALSE)
  if (!isTRUE(result$ok)) {
    stop(darl_error(result$error, result$diagnostics))
  }
  if (!is.null(on_warning)) lapply(result$warnings, on_warning)
  result$value
}

# A configuration Darl refused, or a request it could not carry out. The
# message is the diagnostics as text, as the darl command prints them.
darl_error <- function(message, diagnostics) {
  structure(
    class = c("darl_error", "error", "condition"),
    list(message = message, call = NULL, diagnostics = diagnostics)
  )
}

compact <- function(x) Filter(Negate(is.null), x)
