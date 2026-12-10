defmodule Darl.Diagnostic do
  @moduledoc """
  A problem Darl found: an error that refused the configuration, or a
  warning it reported without refusing it.

  `severity` is `"error"` or `"warning"`, `code` is such as `"DRL2001"`,
  and `name` is the code's name, such as `"constraint-violated"`. Each
  label points at the text at fault.
  """

  alias Darl.Label

  defstruct [:severity, :code, :name, :message, notes: [], labels: []]

  @type t :: %__MODULE__{
          severity: String.t(),
          code: String.t(),
          name: String.t(),
          message: String.t(),
          notes: [String.t()],
          labels: [Label.t()]
        }

  @doc false
  @spec from_map(map()) :: t()
  def from_map(diagnostic) do
    %__MODULE__{
      severity: diagnostic["severity"],
      code: diagnostic["code"],
      name: diagnostic["name"],
      message: diagnostic["message"],
      notes: diagnostic["notes"],
      labels: Enum.map(diagnostic["labels"], &Label.from_map/1)
    }
  end
end
