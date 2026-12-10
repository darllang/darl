# Environment variable mapping

How the `darl` command reads the environment variables a schema claims into Darl values: every construct matches exactly one rule below. The rule kinds, diagnostic codes, and template mode shared by every format are in the [bridges overview](../../bridges/README.md). A rejected rule `n` reports `DRL14nn`.

Environment variables form one layer, read only when a tool is asked to. The schema decides which variables belong to the configuration, with `@env("NAME")` on a field or `env_prefix` on a record ([section 4.11](../../../docs/spec.md#411-environment-variables)).

## Rules

| ID  | Source construct                          | Darl result         | Kind     |
|-----|-------------------------------------------|---------------------|----------|
| E1  | variable a schema field claims            | String at that path | guided   |
| E2  | variable under a claimed prefix, no field | error               | rejected |
| E3  | variable no schema claims                 | ignored             | exact    |
| E4  | variable set to the empty string          | String `""`         | exact    |

## Notes

A variable several fields claim, by `@env` or a prefix, fills each of them under E1. E2 catches misspelled variables such as `NCCL_NVLS_ENABLED` when the schema claims the `NCCL_` prefix. Diagnostics point at a line of an environment snapshot: one `NAME=VALUE` line per claimed variable, sorted by name, shown as the source `environment`. Other variables are never read.
