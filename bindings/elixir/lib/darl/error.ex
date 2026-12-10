defmodule Darl.Error do
  @moduledoc """
  A configuration Darl refused, or a request it could not carry out.

  The message is the diagnostics as text, as the `darl` command prints
  them; `diagnostics` holds each one as a `Darl.Diagnostic`.
  """

  defexception message: "", diagnostics: []

  @type t :: %__MODULE__{message: String.t(), diagnostics: [Darl.Diagnostic.t()]}
end
