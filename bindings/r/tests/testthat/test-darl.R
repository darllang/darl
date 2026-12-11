schema <- "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n"

test_that("darl_load_text fills defaults", {
  config <- darl_load_text('{"port": 8080}', format = "json",
                           schema_text = schema)
  expect_identical(config, list(port = 8080L, mode = "safe"))
})

test_that("darl_load_text reports a violation", {
  error <- expect_error(
    darl_load_text("port = 70000\n", format = "toml", schema_text = schema),
    class = "darl_error"
  )
  diagnostic <- error$diagnostics[[1]]
  expect_identical(diagnostic$code, "DRL2001")
  expect_identical(diagnostic$labels[[1]]$line, 1L)
  expect_match(conditionMessage(error), "70000", fixed = TRUE)
})

test_that("darl_load_file follows the schema line", {
  dir <- withr::local_tempdir()
  writeLines(schema, file.path(dir, "app.schema.darl"), sep = "")
  path <- file.path(dir, "app.darl")
  writeLines("#:schema ./app.schema.darl\n\nport = 443\nmode = fast\n", path,
             sep = "")
  expect_identical(darl_load_file(path), list(port = 443L, mode = "fast"))
})

test_that("bindings keep their types", {
  holes <- "name: String = ${NAME}\ncount: Int = ${COUNT}\n"
  config <- darl_load_text("{}", format = "json", schema_text = holes,
                           bindings = list(NAME = "8", COUNT = 8L))
  expect_identical(config, list(name = "8", count = 8L))
})

test_that("darl_version is set", {
  expect_true(nzchar(darl_version()))
})
